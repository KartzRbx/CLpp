'use strict';
// CL++ for VS Code: connects the editor to `clpp-boot lsp`.

const vscode = require('vscode');
const fs = require('fs');
const path = require('path');
const { LspClient } = require('./client');
const colors = require('./colors');
const { DiscordPresence } = require('./discord');

let client = null;
let extensionPath = __dirname;
let output = null;
let diagnostics = null;
let presence = null;
const versions = new Map();

function serverPath() {
  const configured = vscode.workspace.getConfiguration('clppDev').get('serverPath');
  if (configured) return configured;
  const exe = process.platform === 'win32' ? 'clpp-boot.exe' : 'clpp-boot';
  for (const folder of vscode.workspace.workspaceFolders || []) {
    const candidate = path.join(folder.uri.fsPath, 'bootstrap', 'target', 'release', exe);
    if (fs.existsSync(candidate)) return candidate;
  }
  // Packaged extension: the binaries ship in bin/<platform>-<arch>.
  const bundled = path.join(extensionPath, 'bin', `${process.platform}-${process.arch}`, exe);
  if (fs.existsSync(bundled)) return bundled;
  return 'clpp-boot';
}

function workspaceRoot() {
  const folders = vscode.workspace.workspaceFolders;
  return folders && folders.length ? folders[0].uri.fsPath : undefined;
}

// ---------------------------------------------------------------- conversions

const toPosition = (p) => new vscode.Position(p.line, p.character);
const toRange = (r) => new vscode.Range(toPosition(r.start), toPosition(r.end));
const fromPosition = (p) => ({ line: p.line, character: p.character });

const SYMBOL_KINDS = {
  2: vscode.SymbolKind.Module,
  5: vscode.SymbolKind.Class,
  6: vscode.SymbolKind.Method,
  8: vscode.SymbolKind.Field,
  10: vscode.SymbolKind.Enum,
  11: vscode.SymbolKind.Interface,
  12: vscode.SymbolKind.Function,
  13: vscode.SymbolKind.Variable,
  22: vscode.SymbolKind.EnumMember,
  23: vscode.SymbolKind.Struct,
  26: vscode.SymbolKind.TypeParameter,
};

const COMPLETION_KINDS = {
  2: vscode.CompletionItemKind.Method,
  3: vscode.CompletionItemKind.Function,
  5: vscode.CompletionItemKind.Field,
  6: vscode.CompletionItemKind.Variable,
  7: vscode.CompletionItemKind.Class,
  8: vscode.CompletionItemKind.Interface,
  9: vscode.CompletionItemKind.Module,
  13: vscode.CompletionItemKind.Enum,
  14: vscode.CompletionItemKind.Keyword,
  20: vscode.CompletionItemKind.EnumMember,
  22: vscode.CompletionItemKind.Struct,
};

function toDocumentSymbol(s) {
  const symbol = new vscode.DocumentSymbol(
    s.name,
    s.detail || '',
    SYMBOL_KINDS[s.kind] || vscode.SymbolKind.Variable,
    toRange(s.range),
    toRange(s.selectionRange)
  );
  symbol.children = (s.children || []).map(toDocumentSymbol);
  return symbol;
}

function toCompletion(item) {
  const c = new vscode.CompletionItem(item.label, COMPLETION_KINDS[item.kind] || vscode.CompletionItemKind.Text);
  if (item.detail) c.detail = item.detail;
  if (item.insertText) c.insertText = item.insertText;
  if (item.documentation) c.documentation = new vscode.MarkdownString(item.documentation);
  if (item.sortText) c.sortText = item.sortText;
  // Auto-import: the `link` line the item adds at the top.
  if (item.additionalTextEdits) {
    c.additionalTextEdits = item.additionalTextEdits.map((e) => vscode.TextEdit.replace(toRange(e.range), e.newText));
  }
  return c;
}

// { changes: { uri: [ { range, newText } ] } } -> vscode.WorkspaceEdit
function toWorkspaceEdit(result) {
  const edit = new vscode.WorkspaceEdit();
  for (const [uri, edits] of Object.entries((result && result.changes) || {})) {
    for (const e of edits) edit.replace(vscode.Uri.parse(uri), toRange(e.range), e.newText);
  }
  return edit;
}

// vscode.Diagnostic -> the LSP form the server reads back for quick fixes.
const fromDiagnostic = (d) => ({
  range: { start: fromPosition(d.range.start), end: fromPosition(d.range.end) },
  message: d.message,
  severity: d.severity + 1,
});

const SEVERITY = {
  1: vscode.DiagnosticSeverity.Error,
  2: vscode.DiagnosticSeverity.Warning,
  3: vscode.DiagnosticSeverity.Information,
  4: vscode.DiagnosticSeverity.Hint,
};

function onNotification(method, params) {
  if (method !== 'textDocument/publishDiagnostics') return;
  const uri = vscode.Uri.parse(params.uri);
  diagnostics.set(
    uri,
    params.diagnostics.map((d) => {
      const diag = new vscode.Diagnostic(toRange(d.range), d.message, SEVERITY[d.severity] || vscode.DiagnosticSeverity.Error);
      diag.source = d.source || 'clpp';
      return diag;
    })
  );
}

// ---------------------------------------------------------------- documents

// `.flare`: the contracts of a Cluaupp game, read by the same server.
const LANGUAGES = ['clpp', 'flare'];
const isClpp = (doc) => LANGUAGES.includes(doc.languageId);

function open(doc) {
  if (!client || !isClpp(doc)) return;
  versions.set(doc.uri.toString(), doc.version);
  client.notify('textDocument/didOpen', {
    textDocument: { uri: doc.uri.toString(), languageId: doc.languageId, version: doc.version, text: doc.getText() },
  });
}

function change(doc) {
  if (!client || !isClpp(doc)) return;
  client.notify('textDocument/didChange', {
    textDocument: { uri: doc.uri.toString(), version: doc.version },
    contentChanges: [{ text: doc.getText() }],
  });
}

function close(doc) {
  if (!client || !isClpp(doc)) return;
  versions.delete(doc.uri.toString());
  client.notify('textDocument/didClose', { textDocument: { uri: doc.uri.toString() } });
  diagnostics.delete(doc.uri);
}

async function request(method, doc, position, extra = {}) {
  if (!client) return null;
  try {
    return await client.request(method, {
      textDocument: { uri: doc.uri.toString() },
      ...(position ? { position: fromPosition(position) } : {}),
      ...extra,
    });
  } catch (err) {
    output.appendLine(`${method} failed: ${err.message}`);
    return null;
  }
}

// ---------------------------------------------------------------- lifecycle

async function startServer() {
  const command = serverPath();
  const trace = vscode.workspace.getConfiguration('clppDev').get('trace');
  output.appendLine(`Starting ${command} lsp`);
  client = new LspClient(command, ['lsp'], {
    cwd: workspaceRoot(),
    log: (text) => {
      if (trace) output.appendLine(text);
    },
    onNotification,
    onExit: (code) => {
      output.appendLine(`Language server stopped (${code}).`);
    },
  });
  client.start();
  try {
    await client.request('initialize', {
      processId: process.pid,
      rootUri: workspaceRoot() ? vscode.Uri.file(workspaceRoot()).toString() : null,
      capabilities: {},
    });
    client.notify('initialized', {});
    vscode.workspace.textDocuments.forEach(open);
  } catch (err) {
    vscode.window.showErrorMessage(
      `CL++: could not start the language server (${command}). Build it with "cargo build --release --manifest-path bootstrap/Cargo.toml" or set clppDev.serverPath. ${err.message}`
    );
    client = null;
  }
}

async function stopServer() {
  if (client) {
    const c = client;
    client = null;
    await c.stop();
  }
  diagnostics.clear();
}

function runInTerminal(name, args) {
  const terminal = vscode.window.terminals.find((t) => t.name === name) || vscode.window.createTerminal({ name, cwd: workspaceRoot() });
  terminal.show();
  const quoted = [serverPath(), ...args].map((a) => (/\s/.test(a) ? `"${a}"` : a));
  // PowerShell needs & to run a quoted path.
  const prefix = process.platform === 'win32' && quoted[0].startsWith('"') ? '& ' : '';
  terminal.sendText(prefix + quoted.join(' '));
}

function activate(context) {
  if (context.extensionPath) extensionPath = context.extensionPath;
  output = vscode.window.createOutputChannel('CL++');
  diagnostics = vscode.languages.createDiagnosticCollection('clpp');
  const selector = { language: 'clpp' };
  const everyLanguage = LANGUAGES.map((language) => ({ language }));

  context.subscriptions.push(
    output,
    diagnostics,
    vscode.workspace.onDidOpenTextDocument(open),
    vscode.workspace.onDidChangeTextDocument((e) => change(e.document)),
    vscode.workspace.onDidCloseTextDocument(close),
    vscode.languages.registerHoverProvider(selector, {
      async provideHover(doc, position) {
        const result = await request('textDocument/hover', doc, position);
        if (!result || !result.contents) return null;
        return new vscode.Hover(new vscode.MarkdownString(result.contents.value));
      },
    }),
    vscode.languages.registerDefinitionProvider(selector, {
      async provideDefinition(doc, position) {
        const result = await request('textDocument/definition', doc, position);
        if (!result) return null;
        return new vscode.Location(vscode.Uri.parse(result.uri), toRange(result.range));
      },
    }),
    vscode.languages.registerDocumentSymbolProvider(everyLanguage, {
      async provideDocumentSymbols(doc) {
        const result = await request('textDocument/documentSymbol', doc, null);
        return (result || []).map(toDocumentSymbol);
      },
    }),
    vscode.languages.registerDocumentFormattingEditProvider(selector, {
      async provideDocumentFormattingEdits(doc, options) {
        const result = await request('textDocument/formatting', doc, null, {
          options: { tabSize: options.tabSize, insertSpaces: options.insertSpaces },
        });
        return (result || []).map((edit) => vscode.TextEdit.replace(toRange(edit.range), edit.newText));
      },
    }),
    vscode.languages.registerCompletionItemProvider(
      everyLanguage,
      {
        async provideCompletionItems(doc, position) {
          const result = await request('textDocument/completion', doc, position);
          return (result || []).map(toCompletion);
        },
      },
      '.',
      '@',
      ':'
    ),
    vscode.languages.registerReferenceProvider(selector, {
      async provideReferences(doc, position, context) {
        const result = await request('textDocument/references', doc, position, {
          context: { includeDeclaration: !context || context.includeDeclaration !== false },
        });
        return (result || []).map((l) => new vscode.Location(vscode.Uri.parse(l.uri), toRange(l.range)));
      },
    }),
    vscode.languages.registerRenameProvider(selector, {
      async prepareRename(doc, position) {
        const result = await request('textDocument/prepareRename', doc, position);
        if (!result) throw new Error('This name cannot be renamed (a keyword, a built-in or a standard module member).');
        return { range: toRange(result.range), placeholder: result.placeholder };
      },
      async provideRenameEdits(doc, position, newName) {
        const result = await request('textDocument/rename', doc, position, { newName });
        if (!result) throw new Error(`'${newName}' is not a valid name.`);
        return toWorkspaceEdit(result);
      },
    }),
    vscode.languages.registerSignatureHelpProvider(
      selector,
      {
        async provideSignatureHelp(doc, position) {
          const result = await request('textDocument/signatureHelp', doc, position);
          if (!result || !result.signatures || !result.signatures.length) return null;
          const help = new vscode.SignatureHelp();
          help.signatures = result.signatures.map((s) => {
            const info = new vscode.SignatureInformation(s.label, s.documentation ? new vscode.MarkdownString(s.documentation) : undefined);
            info.parameters = (s.parameters || []).map((p) => new vscode.ParameterInformation(p.label));
            return info;
          });
          help.activeSignature = result.activeSignature || 0;
          help.activeParameter = result.activeParameter || 0;
          return help;
        },
      },
      { triggerCharacters: ['(', ','], retriggerCharacters: [','] }
    ),
    vscode.languages.registerCodeActionsProvider(selector, {
      async provideCodeActions(doc, range, context) {
        const mine = (context.diagnostics || []).filter((d) => d.source === 'clpp');
        if (!mine.length) return [];
        const result = await request('textDocument/codeAction', doc, null, {
          range: { start: fromPosition(range.start), end: fromPosition(range.end) },
          context: { diagnostics: mine.map(fromDiagnostic) },
        });
        return (result || []).map((a) => {
          const action = new vscode.CodeAction(a.title, vscode.CodeActionKind.QuickFix);
          action.edit = toWorkspaceEdit(a.edit);
          action.isPreferred = !!a.isPreferred;
          action.diagnostics = mine.filter((d) => a.diagnostics && a.diagnostics.some((x) => x.message === d.message));
          return action;
        });
      },
    }),
    vscode.languages.registerInlayHintsProvider(selector, {
      async provideInlayHints(doc, range) {
        const result = await request('textDocument/inlayHint', doc, null, {
          range: { start: fromPosition(range.start), end: fromPosition(range.end) },
        });
        return (result || []).map((h) => new vscode.InlayHint(toPosition(h.position), h.label, vscode.InlayHintKind.Type));
      },
    }),
    vscode.languages.registerColorProvider(selector, {
      provideDocumentColors(doc) {
        return colors.findColors(doc.getText()).map(({ start, end, color }) =>
          new vscode.ColorInformation(
            new vscode.Range(doc.positionAt(start), doc.positionAt(end)),
            new vscode.Color(color.red, color.green, color.blue, color.alpha)
          )
        );
      },
      provideColorPresentations(color, context) {
        const original = context && context.document && context.range ? context.document.getText(context.range) : '';
        return colors.presentations(color, original).map((label) => {
          const p = new vscode.ColorPresentation(label);
          if (context && context.range) p.textEdit = vscode.TextEdit.replace(context.range, label);
          return p;
        });
      },
    }),
    vscode.commands.registerCommand('clppDev.runFile', async () => {
      const editor = vscode.window.activeTextEditor;
      if (!editor || !isClpp(editor.document)) {
        vscode.window.showWarningMessage('CL++: open a .clp file first.');
        return;
      }
      await editor.document.save();
      runInTerminal('CL++', [editor.document.uri.fsPath]);
    }),
    vscode.commands.registerCommand('clppDev.runTests', () => runInTerminal('CL++ Tests', ['test', 'tests'])),
    vscode.commands.registerCommand('clppDev.repl', () => runInTerminal('CL++ REPL', ['repl'])),
    // Debugging: `clpp-boot debug` speaks the Debug Adapter Protocol.
    vscode.debug.registerDebugAdapterDescriptorFactory('clpp', {
      createDebugAdapterDescriptor() {
        return new vscode.DebugAdapterExecutable(serverPath(), ['debug'], { cwd: workspaceRoot() });
      },
    }),
    vscode.debug.registerDebugConfigurationProvider('clpp', {
      // F5 without a launch.json: debug the open .clp file.
      resolveDebugConfiguration(folder, config) {
        if (!config.type && !config.request && !config.name) {
          const editor = vscode.window.activeTextEditor;
          if (editor && isClpp(editor.document)) {
            return { type: 'clpp', request: 'launch', name: 'Debug CL++ file', program: editor.document.uri.fsPath };
          }
        }
        if (!config.program) {
          vscode.window.showErrorMessage('CL++: set "program" to the .clp file to debug.');
          return undefined;
        }
        return config;
      },
    }),
    vscode.commands.registerCommand('clppDev.restartServer', async () => {
      await stopServer();
      await startServer();
    }),
    vscode.commands.registerCommand('clppDev.setUpDiscord', async () => {
      const portal = 'Open Developer Portal';
      const choice = await vscode.window.showInformationMessage(
        'Discord Rich Presence needs the Application ID of a Discord app named "CL++". '
          + 'Create it in the Discord Developer Portal (New Application), then paste its Application ID here.',
        portal, 'Paste ID'
      );
      if (!choice) return;
      if (choice === portal) await vscode.env.openExternal(vscode.Uri.parse('https://discord.com/developers/applications'));
      const id = await vscode.window.showInputBox({
        prompt: 'Application ID of the CL++ Discord app',
        placeHolder: '123456789012345678',
        ignoreFocusOut: true,
        validateInput: (v) => (/^\d{17,20}$/.test(v.trim()) ? null : 'An Application ID is a number of 17 to 20 digits'),
      });
      if (!id) return;
      await vscode.workspace.getConfiguration('clppDev.discord').update('clientId', id.trim(), vscode.ConfigurationTarget.Global);
      vscode.window.showInformationMessage('CL++ Rich Presence is on. Open a .clp file and look at your Discord profile.');
    }),
    vscode.workspace.onDidChangeConfiguration(async (e) => {
      if (e.affectsConfiguration('clppDev.serverPath')) {
        await stopServer();
        await startServer();
      }
    })
  );

  presence = new DiscordPresence(discordSettings, (text) => output.appendLine(text));
  const showPresence = () => {
    const editor = vscode.window.activeTextEditor;
    presence.update(editor && editor.document.languageId === 'clpp' ? editor.document : null);
  };
  context.subscriptions.push(
    vscode.window.onDidChangeActiveTextEditor(showPresence),
    vscode.workspace.onDidChangeConfiguration((e) => {
      if (e.affectsConfiguration('clppDev.discord')) showPresence();
    }),
    { dispose: () => presence.dispose() }
  );
  showPresence();

  return startServer();
}

/** Discord Rich Presence settings (clppDev.discord.*). */
function discordSettings() {
  const c = vscode.workspace.getConfiguration('clppDev.discord');
  return {
    enabled: c.get('enabled', true),
    clientId: c.get('clientId', ''),
    showFileName: c.get('showFileName', true),
    showWorkspace: c.get('showWorkspace', true),
    largeImage: c.get('largeImage', 'https://raw.githubusercontent.com/KartzRbx/CLpp/main/docs/brand/clpp-icon-tile.png'),
    buttonUrl: c.get('showGitHubButton', true) ? 'https://github.com/KartzRbx/CLpp' : '',
    workspace: vscode.workspace.name || '',
  };
}

function deactivate() {
  if (presence) presence.dispose();
  return stopServer();
}

module.exports = { activate, deactivate };
