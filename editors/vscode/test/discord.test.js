// Discord Rich Presence against a fake Discord IPC server (not the real app).
//   ELECTRON_RUN_AS_NODE=1 code-executable editors/vscode/test/discord.test.js
const net = require('net');
const os = require('os');
const path = require('path');
const { DiscordPresence } = require('../discord');

const pipe = process.platform === 'win32'
  ? `\\\\?\\pipe\\clpp-discord-test-${process.pid}`
  : path.join(os.tmpdir(), `clpp-discord-test-${process.pid}`);

function frame(op, payload) {
  const body = Buffer.from(JSON.stringify(payload));
  const header = Buffer.alloc(8);
  header.writeInt32LE(op, 0);
  header.writeInt32LE(body.length, 4);
  return Buffer.concat([header, body]);
}

const received = [];
const server = net.createServer((socket) => {
  let buffer = Buffer.alloc(0);
  socket.on('data', (data) => {
    buffer = Buffer.concat([buffer, data]);
    while (buffer.length >= 8) {
      const op = buffer.readInt32LE(0);
      const length = buffer.readInt32LE(4);
      if (buffer.length < 8 + length) return;
      const message = JSON.parse(buffer.subarray(8, 8 + length).toString());
      buffer = buffer.subarray(8 + length);
      received.push({ op, message });
      if (op === 0) socket.write(frame(1, { cmd: 'DISPATCH', evt: 'READY', data: { v: 1 } }));
    }
  });
});

let failed = 0;
function check(name, ok, detail) {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${name}${ok ? '' : ': ' + detail}`);
  if (!ok) failed++;
}

const settings = {
  enabled: true, clientId: '123', showFileName: true, showWorkspace: true,
  largeImage: 'clpp', buttonUrl: 'https://github.com/KartzRbx/CLpp', workspace: 'MyGame',
};
const doc = { fileName: path.join('src', 'Main.clp'), lineCount: 42 };
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

server.listen(pipe, async () => {
  const presence = new DiscordPresence(() => settings, () => {});
  presence.pipeFor = (n) => (n === 0 ? pipe : pipe + '-missing-' + n);
  presence.update(doc);
  await wait(300);

  const hello = received.find((r) => r.op === 0);
  check('handshake sends the client id', hello && hello.message.client_id === '123', JSON.stringify(hello));
  const set = received.find((r) => r.op === 1 && r.message.cmd === 'SET_ACTIVITY');
  const activity = set && set.message.args.activity;
  check('activity names the file', activity && activity.details === 'Editing Main.clp', JSON.stringify(activity));
  check('activity names the workspace', activity && activity.state === 'In MyGame', JSON.stringify(activity));
  check('activity shows the CL++ image', activity && activity.assets.large_image === 'clpp' && activity.assets.large_text === 'CL++', JSON.stringify(activity));
  check('activity has the GitHub button', activity && activity.buttons[0].url === 'https://github.com/KartzRbx/CLpp', JSON.stringify(activity));

  settings.showFileName = false;
  settings.showWorkspace = false;
  presence.update(doc);
  await wait(200);
  const hidden = received.filter((r) => r.op === 1).pop().message.args.activity;
  check('file and workspace can be hidden', hidden.details === 'Editing a CL++ file' && hidden.state === '42 lines', JSON.stringify(hidden));

  presence.update(null);
  await wait(200);
  const cleared = received.filter((r) => r.op === 1).pop().message.args;
  check('leaving CL++ clears the activity', cleared.activity === undefined, JSON.stringify(cleared));

  presence.dispose();
  server.close();
  console.log(failed ? `\n${failed} check(s) failed` : '\nall Discord checks passed');
  process.exit(failed ? 1 : 0);
});
