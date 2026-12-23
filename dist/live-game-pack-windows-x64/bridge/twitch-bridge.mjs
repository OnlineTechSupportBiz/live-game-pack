#!/usr/bin/env node
// Copyright 2026 Online Tech Support LLC
// Twitch chat -> Live Game Pack bridge.
// Connects to Twitch chat over the public IRC WebSocket (anonymous read, no API key or login) and
// forwards every PRIVMSG to the app's local API as {type:'chat', user:{id,name,avatar}, text}.
// Usage: node twitch-bridge.mjs --channel your_twitch_channel [--api http://127.0.0.1:4135]
//        node twitch-bridge.mjs --self-test
//        node twitch-bridge.mjs --channel mychannel --dry     (print chat, do not post)

import { pathToFileURL } from 'node:url';

const IRC_URL = 'wss://irc-ws.chat.twitch.tv:443'; // port 443 works behind most firewalls

/** Parses an IRCv3 tag string ("a=b;c=d") into an object. */
export function parseTags(raw) {
  const tags = {};
  for (const part of String(raw || '').split(';')) {
    if (!part) continue;
    const eq = part.indexOf('=');
    const key = eq < 0 ? part : part.slice(0, eq);
    let value = eq < 0 ? '' : part.slice(eq + 1);
    value = value.replace(/\\([s:r\\n])/g, (_, c) => ({ s: ' ', ':': ';', r: '\r', n: '\n' }[c]));
    tags[key] = value;
  }
  return tags;
}

/**
 * Parses one IRC line. Returns { kind:'chat', user:{id,name,avatar}, text } for a normal PRIVMSG,
 * or { kind:'ping' } / { kind:'notice', text } / { kind:'other' }.
 */
export function parseLine(line) {
  let rest = String(line || '').replace(/\r?\n$/, '');
  if (!rest) return { kind: 'other' };
  let tags = {};
  if (rest.startsWith('@')) {
    const sp = rest.indexOf(' ');
    tags = parseTags(rest.slice(1, sp));
    rest = rest.slice(sp + 1).trimStart();
  }
  // :nick!nick@nick.tmi.twitch.tv PRIVMSG #channel :hello
  const m = rest.match(/^(?::([^ ]+)\s+)?([A-Z]+)(?:\s+(.*))?$/);
  if (!m) return { kind: 'other' };
  const prefix = m[1] || '';
  const command = m[2];
  const params = m[3] || '';
  if (command === 'PING') return { kind: 'ping' };
  if (command === 'NOTICE') return { kind: 'notice', text: params };
  if (command !== 'PRIVMSG') return { kind: 'other' };
  const colon = params.indexOf(' :');
  if (colon < 0) return { kind: 'other' };
  const text = params.slice(colon + 2);
  if (!text) return { kind: 'other' };
  const login = prefix.split('!')[0] || 'viewer';
  const id = tags['user-id'] || login;
  const name = tags['display-name'] || login;
  return { kind: 'chat', user: { id: String(id), name, avatar: null }, text };
}

export function toAction(line) {
  const ev = parseLine(line);
  if (ev.kind !== 'chat') return null;
  return { type: 'chat', user: ev.user, text: ev.text };
}

/** Minimal WebSocket lookup: Node 22+ has a global WebSocket; older Node can install the `ws` package. */
async function getWebSocket() {
  if (typeof globalThis.WebSocket === 'function') return globalThis.WebSocket;
  try {
    const mod = await import('ws');
    return mod.default || mod;
  } catch {
    throw new Error('This Node.js has no built-in WebSocket. Use Node.js 22+ (or run: npm install ws).');
  }
}

export async function connect({ channel, api, dry, log, WebSocketImpl }) {
  const WS = WebSocketImpl || await getWebSocket();
  const nick = `justinfan${10000 + Math.floor(Math.random() * 80000)}`;
  const url = IRC_URL;
  let ws;
  let closed = false;
  let joinSent = false;

  const send = (text) => { try { ws.send(text); } catch { /* ignore */ } };

  const post = async (action) => {
    if (dry) { log(`chat ${action.user.name}: ${action.text}`); return; }
    try {
      const res = await fetch(`${api}/api/action`, {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify(action),
        signal: AbortSignal.timeout(4000),
      });
      if (!res.ok) log(`API returned ${res.status}`);
    } catch (err) {
      log(`API error: ${err.message}`);
    }
  };

  const connectOnce = () => new Promise((resolve, reject) => {
    ws = new WS(url);
    let settled = false;
    const fail = (err) => { if (!settled) { settled = true; reject(err); } };

    ws.onopen = () => {
      send('CAP REQ :twitch.tv/tags twitch.tv/commands');
      send('PASS SCHMOOPIIE'); // anonymous chat read; any password works with justinfan nicknames
      send(`NICK ${nick}`);
      log(`connected to Twitch chat for #${channel}`);
    };
    ws.onmessage = (event) => {
      const data = typeof event.data === 'string' ? event.data : String(event.data);
      for (const raw of data.split(/\r?\n/)) {
        const line = raw.trim();
        if (!line) continue;
        const ev = parseLine(line);
        if (ev.kind === 'ping') { send('PONG :tmi.twitch.tv'); continue; }
        if (/ 001 /.test(line)) {
          if (!joinSent) { joinSent = true; send(`JOIN #${channel}`); }
          continue;
        }
        if (/ JOIN #/.test(line)) {
          if (!settled) { settled = true; resolve(); }
          continue;
        }
        if (ev.kind === 'chat') {
          const action = toAction(line);
          if (action) post(action);
        } else if (/ RECONNECT /.test(line)) {
          log('Twitch asked us to reconnect');
          try { ws.close(); } catch { /* ignore */ }
        }
      }
    };
    ws.onerror = (e) => {
      log(`socket error${e?.message ? ': ' + e.message : ''}`);
      fail(new Error('websocket error'));
    };
    ws.onclose = () => {
      if (closed) return;
      log('disconnected; reconnecting in 5s');
      setTimeout(() => { connectOnce().catch(() => {}); }, 5000);
    };
    setTimeout(() => { if (!settled && joinSent) { settled = true; resolve(); } }, 4000);
    setTimeout(() => fail(new Error('timed out joining channel (is the channel name spelled right?)')), 15000);
  });

  await connectOnce();
  return { close: () => { closed = true; try { ws.close(); } catch { /* ignore */ } } };
}

function selfTest() {
  const chat = toAction('@badge-info=;badges=;color=#FF0000;display-name=Maya_R;emotes=;id=abc;mod=0;room-id=1;subscriber=0;tmi-sent-ts=1;turbo=0;user-id=4242;user-type= :maya_r!maya_r@maya_r.tmi.twitch.tv PRIVMSG #mychannel :Texas');
  const checks = [
    [Boolean(chat), 'parses PRIVMSG into an action'],
    [chat?.user?.id === '4242', 'keeps the numeric user id'],
    [chat?.user?.name === 'Maya_R', 'uses the display name'],
    [chat?.text === 'Texas', 'keeps the chat text'],
    [toAction('PING :tmi.twitch.tv') === null, 'ignores PING'],
    [toAction(':maya_r!maya_r@maya_r.tmi.twitch.tv JOIN #mychannel') === null, 'ignores JOIN'],
    [parseLine('@display-name=Bob;user-id=7 :bob!bob@bob.tmi.twitch.tv PRIVMSG #x :hi there :).').text === 'hi there :).', 'keeps colons in the message'],
    [toAction(':bob!bob@bob.tmi.twitch.tv PRIVMSG #x :A')?.user?.id === 'bob', 'falls back to the login when user-id is missing'],
  ];
  let failed = 0;
  for (const [ok, label] of checks) { console.log(`${ok ? 'ok  ' : 'FAIL'} ${label}`); if (!ok) failed += 1; }
  if (failed) { console.error(`${failed} check(s) failed`); process.exit(1); }
  console.log('twitch bridge self-test passed');
}

async function main() {
  const args = process.argv.slice(2);
  if (args.includes('--self-test')) { selfTest(); return; }
  let channel = process.env.TWITCH_CHANNEL || '';
  let api = process.env.PACK_API || 'http://127.0.0.1:4135';
  let dry = false;
  for (let i = 0; i < args.length; i += 1) {
    const a = args[i];
    if (a === '--channel' || a === '--user') channel = args[++i] || channel;
    else if (a.startsWith('--channel=')) channel = a.slice(10);
    else if (a.startsWith('--user=')) channel = a.slice(7);
    else if (a === '--api') api = args[++i] || api;
    else if (a.startsWith('--api=')) api = a.slice(6);
    else if (a === '--dry') dry = true;
    else if (a === '-h' || a === '--help') {
      console.log('Usage: node twitch-bridge.mjs --channel <twitch_channel> [--api http://127.0.0.1:4135] [--dry]');
      console.log('       node twitch-bridge.mjs --self-test');
      return;
    }
  }
  channel = String(channel).trim().replace(/^#/, '').toLowerCase();
  if (!channel) { console.error('Missing Twitch channel. Pass --channel <name> or set TWITCH_CHANNEL.'); process.exit(2); }
  const log = (msg) => console.log(`[${new Date().toLocaleTimeString()}] ${msg}`);

  if (!dry) {
    try {
      const res = await fetch(`${api}/health`, { signal: AbortSignal.timeout(3000) });
      if (!res.ok) throw new Error(`status ${res.status}`);
      log(`Live Game Pack API is up at ${api}`);
    } catch (err) {
      log(`Live Game Pack API not reachable at ${api} (${err.message}).`);
      log('Start live-game-pack first, then run this bridge again.');
      process.exit(1);
    }
  }
  await connect({ channel, api, dry, log });
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((err) => { console.error(err.message || err); process.exit(1); });
}
