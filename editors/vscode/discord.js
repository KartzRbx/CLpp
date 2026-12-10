'use strict';
// Discord Rich Presence: while a .clp file is open, Discord shows "Playing CL++"
// with the CL++ icon, the file and the workspace. It talks to the Discord
// desktop app over its local IPC socket, so nothing is sent to the internet
// by the extension and no npm package is needed.
//
// Frames: a header of two little-endian int32 (opcode, length), then JSON.
// Opcode 0 is the handshake, 1 a command, 2 close, 3 ping, 4 pong.

const net = require('net');
const path = require('path');

const RETRY_MS = 15000;

class DiscordPresence {
  /** @param {() => object} settings  @param {(text: string) => void} log */
  constructor(settings, log) {
    this.settings = settings;
    this.log = log;
    this.socket = null;
    this.ready = false;
    this.buffer = Buffer.alloc(0);
    this.retry = null;
    this.pending = null;     // the activity to send once connected (null clears it)
    this.started = Date.now();
    this.disposed = false;
    this.lastKey = '';
    this.pipeFor = pipePath;  // tests point it at a fake Discord
  }

  /** Shows the file (a vscode.TextDocument) or clears the activity (null). */
  update(document) {
    const s = this.settings();
    if (!s.enabled || !s.clientId) {
      this.close();
      return;
    }
    const activity = document ? this.activity(document, s) : null;
    const key = JSON.stringify(activity && { ...activity, timestamps: null });
    if (key === this.lastKey && this.ready) return;
    this.lastKey = key;
    this.pending = activity;
    if (this.ready) this.send();
    else this.connect();
  }

  activity(document, s) {
    const file = path.basename(document.fileName);
    const lines = document.lineCount;
    const activity = {
      details: s.showFileName ? `Editing ${file}` : 'Editing a CL++ file',
      state: s.showWorkspace && s.workspace ? `In ${s.workspace}` : `${lines} line${lines === 1 ? '' : 's'}`,
      timestamps: { start: this.started },
      assets: { large_image: s.largeImage, large_text: 'CL++' },
      instance: false,
    };
    if (s.buttonUrl) activity.buttons = [{ label: 'CL++ on GitHub', url: s.buttonUrl }];
    return activity;
  }

  connect() {
    if (this.socket || this.disposed) return;
    this.tryPipe(0);
  }

  tryPipe(n) {
    if (n > 9) {
      this.scheduleRetry();
      return;
    }
    const socket = net.createConnection(this.pipeFor(n));
    const fail = () => {
      socket.removeAllListeners();
      socket.destroy();
      this.tryPipe(n + 1);
    };
    socket.once('error', fail);
    socket.once('connect', () => {
      socket.removeListener('error', fail);
      this.socket = socket;
      socket.on('data', (data) => this.receive(data));
      socket.on('error', () => this.reset());
      socket.on('close', () => this.reset());
      this.write(0, { v: 1, client_id: this.settings().clientId });
    });
  }

  receive(data) {
    this.buffer = Buffer.concat([this.buffer, data]);
    while (this.buffer.length >= 8) {
      const op = this.buffer.readInt32LE(0);
      const length = this.buffer.readInt32LE(4);
      if (this.buffer.length < 8 + length) return;
      const body = this.buffer.subarray(8, 8 + length).toString('utf8');
      this.buffer = this.buffer.subarray(8 + length);
      let message = {};
      try {
        message = JSON.parse(body);
      } catch (e) {
        continue;
      }
      if (op === 3) {
        this.write(4, message);
      } else if (op === 2) {
        this.log(`Discord closed the connection: ${message.message || body}`);
        this.reset();
      } else if (message.evt === 'READY') {
        this.ready = true;
        this.log('Discord Rich Presence connected.');
        this.send();
      } else if (message.evt === 'ERROR') {
        this.log(`Discord: ${message.data && message.data.message}`);
      }
    }
  }

  send() {
    this.write(1, {
      cmd: 'SET_ACTIVITY',
      args: { pid: process.pid, activity: this.pending || undefined },
      nonce: `${Date.now()}-${Math.random()}`,
    });
  }

  write(op, payload) {
    if (!this.socket) return;
    const body = Buffer.from(JSON.stringify(payload), 'utf8');
    const header = Buffer.alloc(8);
    header.writeInt32LE(op, 0);
    header.writeInt32LE(body.length, 4);
    this.socket.write(Buffer.concat([header, body]));
  }

  /** Discord is closed or restarted: try again later, quietly. */
  reset() {
    const wasConnected = this.socket !== null;
    if (this.socket) {
      this.socket.removeAllListeners();
      this.socket.destroy();
    }
    this.socket = null;
    this.ready = false;
    this.buffer = Buffer.alloc(0);
    if (wasConnected) this.scheduleRetry();
  }

  scheduleRetry() {
    if (this.retry || this.disposed) return;
    this.retry = setTimeout(() => {
      this.retry = null;
      if (this.pending) this.connect();
    }, RETRY_MS);
  }

  close() {
    if (this.retry) clearTimeout(this.retry);
    this.retry = null;
    if (this.socket && this.ready) {
      this.pending = null;
      this.send();
    }
    if (this.socket) {
      this.socket.removeAllListeners();
      this.socket.destroy();
    }
    this.socket = null;
    this.ready = false;
    this.lastKey = '';
  }

  dispose() {
    this.disposed = true;
    this.close();
  }
}

function pipePath(n) {
  if (process.platform === 'win32') return `\\\\?\\pipe\\discord-ipc-${n}`;
  const dir = process.env.XDG_RUNTIME_DIR || process.env.TMPDIR || process.env.TMP || process.env.TEMP || '/tmp';
  return path.join(dir.replace(/\/$/, ''), `discord-ipc-${n}`);
}

module.exports = { DiscordPresence, pipePath };
