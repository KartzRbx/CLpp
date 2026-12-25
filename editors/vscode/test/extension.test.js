'use strict';
// Runs extension.js against a fake `vscode` module and the real clpp-boot server.
// Build clpp-boot first, then run with any Node.js, e.g. VS Code's own:
//   ELECTRON_RUN_AS_NODE=1 code-executable editors/vscode/test/extension.test.js
const fs = require('fs');
const path = require('path');
const Module = require('module');

const EXT = path.join(__dirname, '..');
const ROOT = path.join(EXT, '..', '..').split(path.sep).join('/');
let failures = 0;
const check = (ok, label) => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${label}`);
  if (!ok) failures++;
};

// ---- static checks
for (const f of ['package.json', 'language-configuration.json', 'syntaxes/clpp.tmLanguage.json', 'snippets/clpp.json']) {
  try {
    JSON.parse(fs.readFileSync(path.join(EXT, f), 'utf8'));
    check(true, `valid JSON: ${f}`);
  } catch (e) {
    check(false, `valid JSON: ${f}: ${e.message}`);
  }
}
const grammar = JSON.parse(fs.readFileSync(path.join(EXT, 'syntaxes/clpp.tmLanguage.json'), 'utf8'));
let regexCount = 0;
(function walk(node) {
  if (Array.isArray(node)) return node.forEach(walk);
  if (node && typeof node === 'object') {
    for (const k of ['match', 'begin', 'end']) {
      if (typeof node[k] === 'string') {
        regexCount++;
        try {
          new RegExp(node[k]);
        } catch (e) {
          check(false, `regex ${k}: ${node[k]}: ${e.message}`);
        }
      }
    }
    Object.values(node).forEach(walk);
  }
})(grammar);
check(regexCount > 30, `${regexCount} grammar regexes compile`);
// A few tokenization spot checks with the line patterns.
const lineComment = new RegExp(grammar.repository.comments.patterns[2].match);
check(lineComment.test('<< note') && !/^<<\{/.test('<< note'), 'line comment pattern');
// The function declaration rule: found by its shape, not its position in the list.
const decl = new RegExp(grammar.repository.declarations.patterns.find((p) => (p.match || '').startsWith('^\\s*(?:(export|public|private)')).match);
const m = decl.exec('    array<Ast.DocTag> ParseDocComment() {');
check(m && m[2] === 'array<Ast.DocTag>' && m[3] === 'ParseDocComment', 'function declaration pattern captures type and name');

// ---- fake vscode
const registered = {};
const diagnosticsByUri = new Map();
let diagResolve;
const diagArrived = new Promise((r) => (diagResolve = r));
class Position { constructor(l, c) { this.line = l; this.character = c; } }
class Range { constructor(s, e) { this.start = s; this.end = e; } }
const uriOf = (p) => ({ fsPath: p, toString: () => 'file:///' + p.replace(/\\/g, '/') });
const vscode = {
  Position, Range,
  Location: class { constructor(uri, range) { this.uri = uri; this.range = range; } },
  Hover: class { constructor(c) { this.contents = c; } },
  MarkdownString: class { constructor(v) { this.value = v; } },
  DocumentSymbol: class { constructor(name, detail, kind, range, sel) { Object.assign(this, { name, detail, kind, range, sel }); this.children = []; } },
  CompletionItem: class { constructor(label, kind) { this.label = label; this.kind = kind; } },
  TextEdit: { replace: (range, newText) => ({ range, newText }) },
  Color: class { constructor(red, green, blue, alpha) { Object.assign(this, { red, green, blue, alpha }); } },
  ColorInformation: class { constructor(range, color) { this.range = range; this.color = color; } },
  ColorPresentation: class { constructor(label) { this.label = label; } },
  Diagnostic: class { constructor(range, message, severity) { Object.assign(this, { range, message, severity }); } },
  WorkspaceEdit: class { constructor() { this.entries = []; } replace(uri, range, newText) { this.entries.push({ uri: uri.toString(), range, newText }); } },
  SignatureHelp: class { constructor() { this.signatures = []; } },
  SignatureInformation: class { constructor(label, documentation) { Object.assign(this, { label, documentation }); this.parameters = []; } },
  ParameterInformation: class { constructor(label) { this.label = label; } },
  CodeAction: class { constructor(title, kind) { Object.assign(this, { title, kind }); } },
  CodeActionKind: { QuickFix: 'quickfix' },
  InlayHint: class { constructor(position, label, kind) { Object.assign(this, { position, label, kind }); } },
  InlayHintKind: { Type: 1 },
  SymbolKind: { Module: 1, Class: 4, Method: 5, Field: 7, Enum: 9, Function: 11, Variable: 12, EnumMember: 21, Struct: 22, TypeParameter: 25 },
  CompletionItemKind: { Method: 1, Function: 2, Field: 4, Variable: 5, Class: 6, Module: 8, Enum: 12, Keyword: 13, EnumMember: 19, Struct: 21, Text: 0 },
  DiagnosticSeverity: { Error: 0, Warning: 1, Information: 2, Hint: 3 },
  Uri: { parse: (s) => ({ toString: () => s }), file: (p) => uriOf(p) },
  window: {
    createOutputChannel: () => ({ appendLine: (t) => console.log('   [output] ' + t), dispose() {} }),
    showErrorMessage: (t) => console.log('   [error] ' + t),
    showWarningMessage: () => {},
    onDidChangeActiveTextEditor: () => ({ dispose() {} }),
    activeTextEditor: undefined,
    terminals: [],
  },
  workspace: {
    workspaceFolders: [{ uri: uriOf(ROOT) }],
    textDocuments: [],
    // CLPP_SERVER tests a clpp-boot built somewhere else.
    getConfiguration: () => ({ get: (k) => (k === 'serverPath' ? process.env.CLPP_SERVER : undefined) }),
    onDidOpenTextDocument: (fn) => { registered.open = fn; return { dispose() {} }; },
    onDidChangeTextDocument: () => ({ dispose() {} }),
    onDidCloseTextDocument: () => ({ dispose() {} }),
    onDidChangeConfiguration: () => ({ dispose() {} }),
  },
  languages: {
    createDiagnosticCollection: () => ({
      set: (uri, list) => { diagnosticsByUri.set(uri.toString(), list); diagResolve(); },
      delete() {}, clear() {}, dispose() {},
    }),
    registerHoverProvider: (_, p) => { registered.hover = p; return { dispose() {} }; },
    registerDefinitionProvider: (_, p) => { registered.definition = p; return { dispose() {} }; },
    registerDocumentSymbolProvider: (_, p) => { registered.symbols = p; return { dispose() {} }; },
    registerCompletionItemProvider: (_, p, ...triggers) => { registered.completion = p; registered.triggers = triggers; return { dispose() {} }; },
    registerDocumentFormattingEditProvider: (_, p) => { registered.format = p; return { dispose() {} }; },
    registerColorProvider: (_, p) => { registered.colors = p; return { dispose() {} }; },
    registerReferenceProvider: (_, p) => { registered.references = p; return { dispose() {} }; },
    registerRenameProvider: (_, p) => { registered.rename = p; return { dispose() {} }; },
    registerSignatureHelpProvider: (_, p, meta) => { registered.signature = p; registered.signatureMeta = meta; return { dispose() {} }; },
    registerCodeActionsProvider: (_, p) => { registered.actions = p; return { dispose() {} }; },
    registerInlayHintsProvider: (_, p) => { registered.inlay = p; return { dispose() {} }; },
  },
  DebugAdapterExecutable: class { constructor(command, args, options) { Object.assign(this, { command, args, options }); } },
  debug: {
    registerDebugAdapterDescriptorFactory: (type, f) => { registered.debugType = type; registered.debugFactory = f; return { dispose() {} }; },
    registerDebugConfigurationProvider: (type, p) => { registered.debugConfig = p; return { dispose() {} }; },
  },
  commands: { registerCommand: (name) => { (registered.commands = registered.commands || []).push(name); return { dispose() {} }; } },
};
const originalLoad = Module._load;
Module._load = function (request, ...rest) {
  if (request === 'vscode') return vscode;
  return originalLoad.call(this, request, ...rest);
};

// A document with one deliberate error.
const file = path.join(ROOT, 'src/parser/parser.clp').replace(/\\/g, '/');
const text = fs.readFileSync(file, 'utf8');
const broken = text.replace('bool IsAtEnd() {', 'bool IsAtEnd() {\n        post(notDefinedAnywhere)');
const doc = { uri: uriOf(file), languageId: 'clpp', version: 1, getText: () => broken };
vscode.workspace.textDocuments.push(doc);

const positionIn = (source, i) => {
  const before = source.slice(0, i);
  return new Position(before.split('\n').length - 1, i - before.lastIndexOf('\n') - 1);
};
const posOf = (needle, offset) => positionIn(broken, broken.indexOf(needle) + offset);

// A document for the newer editor features.
const featuresFile = path.join(EXT, 'test/fixtures/features.clp').replace(/\\/g, '/');
const featuresText = fs.readFileSync(featuresFile, 'utf8').replace(/\r\n/g, '\n');
const features = {
  uri: uriOf(featuresFile),
  languageId: 'clpp',
  version: 1,
  getText: (range) => {
    if (!range) return featuresText;
    const lines = featuresText.split('\n');
    return lines[range.start.line].slice(range.start.character, range.end.character);
  },
  positionAt: (offset) => positionIn(featuresText, offset),
};
vscode.workspace.textDocuments.push(features);

// Every def feature: target typing, generic bases, chains, nested initializers.
const defsFile = path.join(EXT, 'test/fixtures/defs.clp').replace(/\\/g, '/');
const defsText = fs.readFileSync(defsFile, 'utf8').replace(/\r\n/g, '\n');
const defsDoc = { uri: uriOf(defsFile), languageId: 'clpp', version: 1, getText: () => defsText, positionAt: (o) => positionIn(defsText, o) };
vscode.workspace.textDocuments.push(defsDoc);
const defsPos = (needle, offset) => {
  const i = defsText.indexOf(needle);
  if (i < 0) throw new Error('fixture text not found: ' + needle);
  return positionIn(defsText, i + offset);
};
const defsLine = (needle) => defsText.split('\n').findIndex((l) => l.includes(needle));
const featurePos = (needle, offset) => positionIn(featuresText, featuresText.indexOf(needle) + offset);
const lineOf = (needle) => featuresText.split('\n').findIndex((l) => l.includes(needle));

(async () => {
  const ext = require(path.join(EXT, 'extension.js'));
  await ext.activate({ subscriptions: [] });
  check(registered.commands.length === 5, 'commands registered: ' + registered.commands.join(', '));
  check(registered.triggers.join('') === '.@:', 'completion trigger characters');

  await Promise.race([diagArrived, new Promise((r) => setTimeout(r, 5000))]);
  const diags = diagnosticsByUri.get(doc.uri.toString()) || [];
  check(diags.length === 1 && /notDefinedAnywhere/.test(diags[0].message), `diagnostic: ${diags.map((d) => d.message).join(' | ')}`);

  const hover = await registered.hover.provideHover(doc, posOf('docs = @ParseDocComment()', 9));
  check(hover && /ParseDocComment/.test(hover.contents.value), 'hover on @ParseDocComment');

  const def = await registered.definition.provideDefinition(doc, posOf('Ast.NodeKind::DefDeclaration', 15));
  check(def && /ast\.clp$/.test(def.uri.toString()), `definition of NodeKind::DefDeclaration -> ${def && def.uri.toString()}`);

  const symbols = await registered.symbols.provideDocumentSymbols(doc);
  const parserSym = symbols.find((s) => s.name === 'Parser');
  check(parserSym && parserSym.children.length > 50, `outline: ${symbols.map((s) => s.name).join(', ')}`);

  const completions = await registered.completion.provideCompletionItems(doc, posOf('@Tokens[@Current].Kind', 1));
  check(completions.some((c) => c.label === 'Tokens'), `completion after @ (${completions.length} items)`);

  // parser.clp ends many statements with ';', which Format Document removes.
  const edits = await registered.format.provideDocumentFormattingEdits(doc, { tabSize: 4, insertSpaces: true });
  check(
    edits.length === 1 && !/;\r?\n/.test(edits[0].newText) && edits[0].newText.includes('export def Parser {'),
    'format document returns one edit without trailing semicolons'
  );

  // 1. auto variables: x.Name goes to the field of the inferred def.
  const playerName = lineOf('def Player') + 1;
  const autoDef = await registered.definition.provideDefinition(features, featurePos('post(x.Name)', 7));
  check(autoDef && autoDef.range.start.line === playerName, `definition of x.Name on an auto variable -> line ${autoDef && autoDef.range.start.line}`);
  const autoHover = await registered.hover.provideHover(features, featurePos('post(x.Name)', 7));
  check(autoHover && /string Player\.Name/.test(autoHover.contents.value), 'hover on x.Name of an auto variable');
  const xHover = await registered.hover.provideHover(features, featurePos('post(x.Name)', 5));
  check(xHover && /Player x = Player \{/.test(xHover.contents.value), 'hover on an auto variable shows the inferred type');

  // 2. field names inside `Player { Name = ... }`.
  const initDef = await registered.definition.provideDefinition(features, featurePos('Player { Name = "Ada"', 10));
  check(initDef && initDef.range.start.line === playerName, `definition of Name in an initializer -> line ${initDef && initDef.range.start.line}`);
  const initHover = await registered.hover.provideHover(features, featurePos('Player { Name = "Ada"', 10));
  check(initHover && /Value:\*\* `"Ada"`/.test(initHover.contents.value), 'hover on Name in an initializer shows its value');
  const pHover = await registered.hover.provideHover(features, featurePos('Player p =', 7));
  check(pHover && /Name = "Ada",/.test(pHover.contents.value) && /Health = 50/.test(pHover.contents.value), 'hover on the variable shows the values it is created with');
  const autoComplete = await registered.completion.provideCompletionItems(features, featurePos('post(x.Name)', 7));
  check(autoComplete.some((c) => c.label === 'Tint'), 'completion after x. on an auto variable');

  const inInit = await registered.completion.provideCompletionItems(features, featurePos('Name = "Eve"\n', 13));
  const initLabels = inInit.map((c) => c.label).sort().join(',');
  check(initLabels === 'Health,Tint' && inInit.every((c) => c.insertText === `${c.label} = `), `completion inside Player { } offers unset fields: ${initLabels}`);

  // 4. an override without a doc comment shows the base method's.
  const overrideHover = await registered.hover.provideHover(features, featurePos('post(d.GetValue', 7));
  check(
    overrideHover && /Aki cria uma breve descrição/.test(overrideHover.contents.value) && /inherited from `Base\.GetValue`/.test(overrideHover.contents.value),
    'hover on an override shows the inherited doc comment'
  );
  const overrideDecl = await registered.hover.provideHover(features, featurePos('number GetValue() {\n        return 2', 8));
  check(overrideDecl && /Insere o return da função/.test(overrideDecl.contents.value), 'hover on the overriding declaration shows the inherited doc comment');

  // def QA: hover text, definition line and completion labels at many points.
  const hoverAt = async (needle, offset) => {
    const h = await registered.hover.provideHover(defsDoc, defsPos(needle, offset));
    return h ? h.contents.value : '';
  };
  const defLineAt = async (needle, offset) => {
    const d = await registered.definition.provideDefinition(defsDoc, defsPos(needle, offset));
    return d ? `${path.basename(d.uri.toString())}:${d.range.start.line}` : 'none';
  };
  const labelsAt = async (needle, offset) =>
    (await registered.completion.provideCompletionItems(defsDoc, defsPos(needle, offset))).map((c) => c.label).join(',');
  const defsClp = (needle) => `defs.clp:${defsLine(needle)}`;
  const hovers = [
    ['def Box<T>', 8, /type parameter T of def Box<T>/],
    ['Inventory Bag = { Gold', 18, /number Inventory\.Gold[\s\S]*Value:\*\* `10`/],
    ['post(@Key', 6, /number Pair\.Key/],
    ['Box<number> count = {}', 12, /Box<number> count = \{\}/],
    ['count.Set(7)', 6, /void Box\.Set\(number value\)/],
    ['Player p = { Name', 13, /string Player\.Name[\s\S]*Value:\*\* `"Ada"`/],
    ['Key = 1', 0, /number Pair\.Key[\s\S]*Value:\*\* `1`/],
    ['Pos = { X', 8, /number Vec2\.X/],
    ['Player p =', 7, /Player p = \{\n {4}Name = "Ada",/],
    ['p.Twice().Name', 10, /string Player\.Name/],
    ['p.Get()', 2, /string Pair\.Get\(\)/],
    ['party[0].Health', 9, /number Player\.Health = 100/],
    ['maybe.Name', 6, /string Player\.Name/],
    ['boxed.Value', 6, /number Box\.Value/],
    ['def Hero:Player', 9, /def Player:Pair<number, string> \{/],
  ];
  for (const [needle, offset, expect] of hovers) {
    const value = await hoverAt(needle, offset);
    check(expect.test(value), `def hover ${needle}+${offset}: ${value.split('\n').slice(0, 2).join(' ')}`);
  }
  const definitions = [
    ['Player p = { Name', 13, defsClp('    string Name')],
    ['Key = 1', 0, defsClp('    K Key')],
    ['Pos = { X', 8, 'geo.clp:1'],
    ['p.Pos.Sum()', 6, 'geo.clp:4'],
    ['def Player:Pair', 11, defsClp('def Pair<K, V>')],
    ['Inventory Bag = { Gold', 18, defsClp('number Gold = 5')],
  ];
  for (const [needle, offset, expect] of definitions) {
    const got = await defLineAt(needle, offset);
    check(got === expect, `def definition ${needle}+${offset} -> ${got} (expected ${expect})`);
  }
  const defCompletions = [
    ['p.Bag.Gold', 6, 'Items,Gold'],
    ['p.Twice().Name', 10, 'Name,Health,Pos,Bag,Spare,Twice,Key,Value,Get'],
    ['party[0].Health', 9, 'Name,Health,Pos,Bag,Spare,Twice,Key,Value,Get'],
    ['count.Set', 6, 'Value,History,Set,Self'],
    ['@Bag.Gold', 5, 'Items,Gold'],
    ['{ X = 1', 2, 'X,Y'],
    ['Hero { Name', 7, 'Level,Name,Health,Pos,Bag,Spare,Key,Value'],
  ];
  for (const [needle, offset, expect] of defCompletions) {
    const got = await labelsAt(needle, offset);
    check(got === expect, `def completion ${needle}+${offset}: ${got}`);
  }
  const defsDiags = diagnosticsByUri.get(defsDoc.uri.toString()) || [];
  check(defsDiags.filter((d) => d.severity === vscode.DiagnosticSeverity.Error).length === 0, `defs fixture has no errors: ${defsDiags.map((d) => d.message).join(' | ')}`);

  // `zed::Get()`: the editor shows the suggestion under the error.
  const scopeDoc = { uri: uriOf(path.join(EXT, 'test/fixtures/scope.clp')), languageId: 'clpp', version: 1, getText: () => 'def Hero {\n    string Name\n    string Get() {\n        return @Name\n    }\n}\nHero zed = { Name = "Zed" }\nzed::Get()\n' };
  registered.open(scopeDoc);
  for (let waited = 0; waited < 5000 && !diagnosticsByUri.has(scopeDoc.uri.toString()); waited += 20) {
    await new Promise((r) => setTimeout(r, 20));
  }
  const scopeDiags = diagnosticsByUri.get(scopeDoc.uri.toString()) || [];
  check(scopeDiags.some((d) => /^'::' needs an enum class[\s\S]*\nhelp: .*use '\.': zed\.Get\(\)/.test(d.message)), `'::' on an object suggests '.': ${scopeDiags.map((d) => d.message).join(' | ')}`);

  // References, rename, signature help, quick fixes and inlay hints.
  const toolsText = [
    'number Clamp(number value, number low, number high) {',
    '    return value',
    '}',
    'number health = Clamp(5, 0, 10)',
    'auto twice = Clamp(health, 0, 99)',
    'post(helth)',
    'post(Clamp(1, 2, 3))',
    '',
  ].join('\n');
  // A contract of a Cluaupp game goes to the same server.
  const flareText = 'event Buy {\n    from: Clent\n    r';
  const flareDoc = { uri: uriOf(path.join(EXT, 'test/fixtures/Remotes.flare')), languageId: 'flare', version: 1, getText: () => flareText };
  registered.open(flareDoc);
  const flareItems = await registered.completion.provideCompletionItems(flareDoc, new vscode.Position(2, 5));
  check(flareItems.map((i) => i.label).join(' ') === 'data rate reliable', `flare completion: ${flareItems.map((i) => i.label).join(' ')}`);
  const { contributes } = JSON.parse(fs.readFileSync(path.join(EXT, 'package.json'), 'utf8'));
  const flareLanguage = contributes.languages.find((l) => l.id === 'flare');
  check(flareLanguage && fs.existsSync(path.join(EXT, flareLanguage.configuration)) && contributes.grammars.every((g) => fs.existsSync(path.join(EXT, g.path))), 'package.json contributes .flare files');

  const toolsDoc = { uri: uriOf(path.join(EXT, 'test/fixtures/tools.clp')), languageId: 'clpp', version: 1, getText: () => toolsText };
  registered.open(toolsDoc);
  for (let waited = 0; waited < 5000 && !diagnosticsByUri.has(toolsDoc.uri.toString()); waited += 20) {
    await new Promise((r) => setTimeout(r, 20));
  }
  const toolsPos = (needle, offset) => positionIn(toolsText, toolsText.indexOf(needle) + offset);
  const refs = await registered.references.provideReferences(toolsDoc, toolsPos('Clamp(5', 1), { includeDeclaration: true });
  check(refs.length === 4, `references of Clamp: ${refs.length} (declaration and three calls)`);
  const prepared = await registered.rename.prepareRename(toolsDoc, toolsPos('health =', 2));
  check(prepared && prepared.placeholder === 'health', 'prepare rename gives the name');
  const renamed = await registered.rename.provideRenameEdits(toolsDoc, toolsPos('health =', 2), 'life');
  check(renamed.entries.length === 2 && renamed.entries.every((e) => e.newText === 'life'), `rename edits: ${renamed.entries.length}`);
  let refused = false;
  try { await registered.rename.provideRenameEdits(toolsDoc, toolsPos('health =', 2), 'while'); } catch (e) { refused = true; }
  check(refused, 'rename to a keyword is refused');
  check(registered.signatureMeta.triggerCharacters.join('') === '(,', 'signature help triggers on ( and ,');
  const sig = await registered.signature.provideSignatureHelp(toolsDoc, toolsPos('post(Clamp(1, ', 14));
  check(sig && sig.signatures[0].label === 'number Clamp(number value, number low, number high)' && sig.activeParameter === 1, `signature help: ${sig && sig.signatures[0].label} param ${sig && sig.activeParameter}`);
  const toolsDiags = (diagnosticsByUri.get(toolsDoc.uri.toString()) || []).map((d) => Object.assign(d, { source: 'clpp' }));
  const fixes = await registered.actions.provideCodeActions(toolsDoc, toolsDiags[0] ? toolsDiags[0].range : new Range(new Position(0, 0), new Position(0, 0)), { diagnostics: toolsDiags });
  check(fixes.some((f) => f.title === "Change to 'health'" && f.edit.entries[0].newText === 'health'), `quick fixes: ${fixes.map((f) => f.title).join(' | ')}`);
  const hints = await registered.inlay.provideInlayHints(toolsDoc, new Range(new Position(0, 0), new Position(20, 0)));
  check(hints.length === 1 && hints[0].label === ': number', `inlay hints: ${hints.map((h) => h.label).join(' | ')}`);

  // The debugger: clpp-boot debug as the adapter, F5 on an open file.
  const adapter = registered.debugFactory.createDebugAdapterDescriptor();
  check(registered.debugType === 'clpp' && adapter.args.join(' ') === 'debug' && /clpp-boot/.test(adapter.command), `debug adapter: ${adapter.command} ${adapter.args.join(' ')}`);
  const given = registered.debugConfig.resolveDebugConfiguration(undefined, { type: 'clpp', request: 'launch', name: 'x', program: 'a.clp' });
  check(given && given.program === 'a.clp', 'a launch configuration with a program is kept');
  const pkg = JSON.parse(fs.readFileSync(path.join(EXT, 'package.json'), 'utf8'));
  check(pkg.contributes.debuggers[0].type === 'clpp' && pkg.contributes.breakpoints[0].language === 'clpp', 'package.json contributes the debugger and breakpoints');

  // 3. color swatches and picker.
  const found = registered.colors.provideDocumentColors(features);
  const literals = found.map((c) => features.getText(c.range));
  const expected = ['#FF8800', 'rgb(0, 128, 255)', '#0f0', 'rgba(255, 0, 0, 0.5)', 'hsl(120, 100%, 50%)', '#11223380'];
  check(JSON.stringify(literals) === JSON.stringify(expected), `color literals found: ${literals.join(' | ')}`);
  const orange = found[0].color;
  check(orange.red === 1 && Math.abs(orange.green - 0x88 / 255) < 1e-9 && orange.blue === 0 && orange.alpha === 1, 'hex color value');
  const green = found[4].color;
  check(Math.abs(green.green - 1) < 1e-9 && green.red < 1e-9 && green.blue < 1e-9, 'hsl color value');
  check(Math.abs(found[3].color.alpha - 0.5) < 1e-9, 'rgba alpha');
  const picked = registered.colors.provideColorPresentations(new vscode.Color(0, 0.5, 1, 1), { document: features, range: found[0].range });
  check(picked[0].label === '#0080FF' && picked[0].textEdit.newText === '#0080FF', `presentation keeps the hex format: ${picked.map((p) => p.label).join(' | ')}`);
  const pickedRgb = registered.colors.provideColorPresentations(new vscode.Color(1, 0, 0, 0.25), { document: features, range: found[1].range });
  check(pickedRgb[0].label === 'rgba(255, 0, 0, 0.25)', `presentation keeps the rgb format with alpha: ${pickedRgb[0].label}`);
  const pickedHsl = registered.colors.provideColorPresentations(new vscode.Color(0, 0, 1, 1), { document: features, range: found[4].range });
  check(pickedHsl[0].label === 'hsl(240, 100%, 50%)', `presentation keeps the hsl format: ${pickedHsl[0].label}`);

  await ext.deactivate();
  console.log(failures === 0 ? '\nall extension checks passed' : `\n${failures} check(s) failed`);
  process.exit(failures === 0 ? 0 : 1);
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
