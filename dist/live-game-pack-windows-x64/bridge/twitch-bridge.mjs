#!/usr/bin/env node
// Copyright 2026 Online Tech Support LLC
// Twitch chat -> Live Game Pack bridge.
//
// Two ways to read Twitch chat:
//   1. EventSub + Helix API (official): needs a Twitch app Client ID (public client) from the
//      developer console. Uses the OAuth Device Code flow the first time (open twitch.tv/activate,
//      type the short code), then stores the token in bridge/twitch-token.json and refreshes it.
//   2. Anonymous IRC WebSocket: no login, no API key. Used automatically when no Client ID is set.
//
// Both forward every chat message to the app's local API as
//   {type:'chat', user:{id,name,handle,avatar}, text}
// The streamer's own messages carry host:true.
// Usage: node twitch-bridge.mjs --channel your_twitch_channel [--api http://127.0.0.1:4135]
//        node twitch-bridge.mjs --self-test
//        node twitch-bridge.mjs --channel mychannel --irc      (force IRC even with a Client ID)
//        node twitch-bridge.mjs --channel mychannel --dry      (print chat, do not post)

import { fileURLToPath, pathToFileURL } from 'node:url';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';

const IRC_URL = 'wss://irc-ws.chat.twitch.tv:443';
const EVENTSOCKET_URL = 'wss://eventsub.wss.twitch.tv/ws';
const SCOPES = 'user:read:chat';
const TOKEN_PATH = fileURLToPath(new URL('./twitch-token.json', import.meta.url));

function loadHostEnv() {
  const path = fileURLToPath(new URL('./host.env', import.meta.url));
  if (!existsSync(path)) return;
  for (const raw of readFileSync(path, 'utf8').split(/\r?\n/)) {
    const line = raw.trim();
    if (!line || line.startsWith('#')) continue;
    const eq = line.indexOf('=');
    if (eq <= 0) continue;
    const key = line.slice(0, eq).trim();
    let value = line.slice(eq + 1).trim();
    if ((value.startsWith('"') && value.endsWith('"')) || (value.startsWith("'") && value.endsWith("'"))) {
      value = value.slice(1, -1);
    }
    if (process.env[key] === undefined || process.env[key] === '') process.env[key] = value;
  }
}

/** Parses an IRCv3 tag string ("a=b;c=d") into an object. */
export function parseTags(raw) {
  const tags = {};
  for (const part of String(raw || '').split(';')) {
    if (!part) continue;
    const eq = part.indexOf('=');
    const key = eq < 0 ? part : part.slice(0, eq);
    let value = eq < 0 ? '' : part.slice(eq + 1);
    value = value.replace(/\\([s:r\n])/g, (_, c) => ({ s: ' ', ':': ';', r: '\r', n: '\n' }[c]));
    tags[key] = value;
  }
  return tags;
}

/** Parses one IRC line. Returns { kind:'chat', user:{id,name,handle,avatar}, text, host } for PRIVMSG. */
export function parseLine(line) {
  let rest = String(line || '').replace(/\r?\n$/, '');
  if (!rest) return { kind: 'other' };
  let tags = {};
  if (rest.startsWith('@')) {
    const sp = rest.indexOf(' ');
    tags = parseTags(rest.slice(1, sp));
    rest = rest.slice(sp + 1).trimStart();
  }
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
  const host = /(^|,)broadcaster\//.test(tags.badges || '');
  return { kind: 'chat', user: { id: String(id), name, handle: login, avatar: null }, text, host };
}

export function toAction(line) {
  const ev = parseLine(line);
  if (ev.kind !== 'chat') return null;
  return { type: 'chat', user: ev.user, text: ev.text, ...(ev.host && { host: true }) };
}

/** Maps an EventSub channel.chat.message payload.event to an action. */
export function eventToAction(event) {
  if (!event) return null;
  const text = event.message?.text;
  if (!text) return null;
  const id = String(event.chatter_user_id || event.chatter_user_login || 'viewer');
  const name = event.chatter_user_name || event.chatter_user_login || id;
  const host = Boolean(event.chatter_user_id) && event.chatter_user_id === event.broadcaster_user_id;
  return { type: 'chat', user: { id, name, handle: event.chatter_user_login || null, avatar: null }, text, ...(host && { host: true }) };
}

async function getWebSocket() {
  if (typeof globalThis.WebSocket === 'function') return globalThis.WebSocket;
  try {
    const mod = await import('ws');
    return mod.default || mod;
  } catch {
    throw new Error('This Node.js has no built-in WebSocket. Use Node.js 22+ (or run: npm install ws).');
  }
}

/** Posts an action to the game API (or prints it with --dry). */
function makePoster({ api, dry, log }) {
  return async (action) => {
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
}

// ---------------------------------------------------------------------------------------------
// OAuth (Device Code) + token storage
// ---------------------------------------------------------------------------------------------

async function formPost(url, params) {
  const res = await fetch(url, {
    method: 'POST',
    headers: { 'content-type': 'application/x-www-form-urlencoded' },
    body: new URLSearchParams(params).toString(),
    signal: AbortSignal.timeout(15000),
  });
  const text = await res.text();
  let json = null;
  try { json = JSON.parse(text); } catch { /* plain text */ }
  return { ok: res.ok, status: res.status, json, text };
}

function saveToken(json, clientId) {
  const record = {
    access_token: json.access_token,
    refresh_token: json.refresh_token,
    expires_at: Date.now() + Math.max(60, Number(json.expires_in) || 0) * 1000,
    scopes: json.scope || SCOPES,
    client_id: clientId,
  };
  try { writeFileSync(TOKEN_PATH, JSON.stringify(record, null, 2)); } catch { /* ignore */ }
  return record;
}

async function validateToken(accessToken) {
  const res = await fetch('https://id.twitch.tv/oauth2/validate', {
    headers: { Authorization: `OAuth ${accessToken}` },
    signal: AbortSignal.timeout(10000),
  });
  if (!res.ok) return null;
  return await res.json();
}

async function deviceFlow({ clientId, log }) {
  const start = await formPost('https://id.twitch.tv/oauth2/device', { client_id: clientId, scopes: SCOPES });
  if (!start.ok || !start.json?.device_code) {
    throw new Error(`Twitch device login failed: ${start.json?.message || start.text || start.status}`);
  }
  const { device_code: deviceCode, user_code: userCode, verification_uri: verifyUri, interval, expires_in: expiresIn } = start.json;
  log('Twitch login needed. Open ' + (verifyUri || 'https://www.twitch.tv/activate') + ' and enter code: ' + userCode);
  const deadline = Date.now() + (Number(expiresIn) || 1800) * 1000;
  let wait = Math.max(1, Number(interval) || 5) * 1000;
  while (Date.now() < deadline) {
    await new Promise((r) => setTimeout(r, wait));
    const poll = await formPost('https://id.twitch.tv/oauth2/token', {
      client_id: clientId,
      scopes: SCOPES,
      device_code: deviceCode,
      grant_type: 'urn:ietf:params:oauth:grant-type:device_code',
    });
    if (poll.ok && poll.json?.access_token) return poll.json;
    const msg = poll.json?.message || '';
    if (msg === 'authorization_pending') continue;
    if (msg === 'slow_down') { wait += 5000; continue; }
    throw new Error(`Twitch device login failed: ${msg || poll.text || poll.status}`);
  }
  throw new Error('Twitch device login expired. Run the bridge again for a new code.');
}

async function refreshToken({ clientId, refreshToken: rt }) {
  const res = await formPost('https://id.twitch.tv/oauth2/token', {
    client_id: clientId,
    grant_type: 'refresh_token',
    refresh_token: rt,
  });
  if (!res.ok || !res.json?.access_token) return null;
  return res.json;
}

/** Returns {accessToken, userId, login} after validating or refreshing the stored token. */
export async function ensureToken({ clientId, log }) {
  let saved = null;
  if (existsSync(TOKEN_PATH)) {
    try { saved = JSON.parse(readFileSync(TOKEN_PATH, 'utf8')); } catch { saved = null; }
  }
  if (saved?.access_token) {
    const info = await validateToken(saved.access_token);
    if (info && String(info.client_id) === String(clientId)) {
      return { accessToken: saved.access_token, userId: info.user_id, login: info.login };
    }
    if (saved.refresh_token) {
      const refreshed = await refreshToken({ clientId, refreshToken: saved.refresh_token });
      if (refreshed) {
        const rec = saveToken(refreshed, clientId);
        const info2 = await validateToken(rec.access_token);
        if (info2) return { accessToken: rec.access_token, userId: info2.user_id, login: info2.login };
      }
    }
  }
  const fresh = await deviceFlow({ clientId, log });
  const rec = saveToken(fresh, clientId);
  const info = await validateToken(rec.access_token);
  if (!info) throw new Error('Twitch token validation failed after login.');
  log(`Twitch login OK as ${info.login}`);
  return { accessToken: rec.access_token, userId: info.user_id, login: info.login };
}

async function helixGet(path, { clientId, accessToken }) {
  const res = await fetch(`https://api.twitch.tv/helix${path}`, {
    headers: { 'Client-Id': clientId, Authorization: `Bearer ${accessToken}` },
    signal: AbortSignal.timeout(10000),
  });
  const text = await res.text();
  let json = null;
  try { json = JSON.parse(text); } catch { /* ignore */ }
  if (!res.ok) throw new Error(`Helix ${path} failed: ${json?.message || text || res.status}`);
  return json;
}

async function subscribeChat({ channelId, userId, sessionId, clientId, accessToken, log }) {
  for (const version of ['2', '1']) {
    const res = await fetch('https://api.twitch.tv/helix/eventsub/subscriptions', {
      method: 'POST',
      headers: {
        'Client-Id': clientId,
        Authorization: `Bearer ${accessToken}`,
        'content-type': 'application/json',
      },
      body: JSON.stringify({
        type: 'channel.chat.message',
        version,
        condition: { broadcaster_user_id: channelId, user_id: userId },
        transport: { method: 'websocket', session_id: sessionId },
      }),
      signal: AbortSignal.timeout(15000),
    });
    const text = await res.text();
    let json = null;
    try { json = JSON.parse(text); } catch { /* ignore */ }
    if (res.ok) { log(`EventSub subscribed to channel.chat.message (v${version})`); return; }
    if (res.status === 409) { log('EventSub subscription already exists for this session'); return; }
    if (version === '1') throw new Error(`EventSub subscription failed: ${json?.message || text || res.status}`);
  }
}

/** Connects to Twitch EventSub over WebSocket and forwards chat messages to the game. */
export async function connectEventSub({ clientId, channel, api, dry, log, WebSocketImpl }) {
  const WS = WebSocketImpl || await getWebSocket();
  const post = makePoster({ api, dry, log });
  let closed = false;
  let token = await ensureToken({ clientId, log });
  const users = await helixGet(`/users?login=${encodeURIComponent(channel)}`, { clientId, accessToken: token.accessToken });
  const broadcaster = users?.data?.[0];
  if (!broadcaster) throw new Error(`Twitch channel "${channel}" not found. Check the spelling.`);
  const channelId = broadcaster.id;
  log(`resolved #${channel} (id ${channelId})`);

  const openSocket = (url) => new Promise((resolve, reject) => {
    const ws = new WS(url);
    let welcomed = false;
    const fail = (err) => { if (!welcomed) { welcomed = true; reject(err); } };
    ws.onmessage = async (event) => {
      const data = typeof event.data === 'string' ? event.data : String(event.data);
      let msg;
      try { msg = JSON.parse(data); } catch { return; }
      const type = msg.metadata?.message_type;
      if (type === 'session_welcome') {
        const sessionId = msg.payload?.session?.id;
        log(`EventSub connected (session ${String(sessionId).slice(0, 8)}...)`);
        try {
          await subscribeChat({ channelId, userId: token.userId, sessionId, clientId, accessToken: token.accessToken, log });
          if (!welcomed) { welcomed = true; resolve({ ws, sessionId }); }
        } catch (err) {
          if (!welcomed) { welcomed = true; reject(err); }
        }
      } else if (type === 'notification') {
        const action = eventToAction(msg.payload?.event);
        if (action) post(action);
      } else if (type === 'session_reconnect') {
        const next = msg.payload?.session?.reconnect_url;
        if (next) { log('EventSub asked us to reconnect'); start(next).catch(() => {}); }
      } else if (type === 'revocation') {
        log(`EventSub subscription revoked: ${msg.payload?.subscription?.status || 'unknown'}`);
      }
    };
    ws.onerror = () => fail(new Error('EventSub websocket error'));
    ws.onclose = () => {
      if (closed) return;
      log('EventSub disconnected; reconnecting in 5s');
      setTimeout(() => { start(EVENTSOCKET_URL).catch(() => {}); }, 5000);
    };
    setTimeout(() => fail(new Error('timed out waiting for Twitch EventSub welcome')), 15000);
  });

  let current = null;
  const start = async (url) => {
    if (closed) return;
    try { current = await openSocket(url); } catch (err) { log(err.message); if (!closed) setTimeout(() => start(EVENTSOCKET_URL).catch(() => {}), 5000); }
  };
  await start(EVENTSOCKET_URL);
  return { mode: 'eventsub', close: () => { closed = true; try { current?.ws?.close(); } catch { /* ignore */ } } };
}

// ---------------------------------------------------------------------------------------------
// Anonymous IRC (no Client ID needed)
// ---------------------------------------------------------------------------------------------

export async function connect({ channel, api, dry, log, WebSocketImpl }) {
  const WS = WebSocketImpl || await getWebSocket();
  const post = makePoster({ api, dry, log });
  const nick = `justinfan${10000 + Math.floor(Math.random() * 80000)}`;
  let ws;
  let closed = false;
  let joinSent = false;

  const send = (text) => { try { ws.send(text); } catch { /* ignore */ } };

  const connectOnce = () => new Promise((resolve, reject) => {
    ws = new WS(IRC_URL);
    let settled = false;
    const fail = (err) => { if (!settled) { settled = true; reject(err); } };

    ws.onopen = () => {
      send('CAP REQ :twitch.tv/tags twitch.tv/commands');
      send('PASS SCHMOOPIIE');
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
    ws.onerror = () => { log('socket error'); fail(new Error('websocket error')); };
    ws.onclose = () => {
      if (closed) return;
      log('disconnected; reconnecting in 5s');
      setTimeout(() => { connectOnce().catch(() => {}); }, 5000);
    };
    setTimeout(() => { if (!settled && joinSent) { settled = true; resolve(); } }, 4000);
    setTimeout(() => fail(new Error('timed out joining channel (is the channel name spelled right?)')), 15000);
  });

  await connectOnce();
  return { mode: 'irc', close: () => { closed = true; try { ws.close(); } catch { /* ignore */ } } };
}

function selfTest() {
  const chat = toAction('@badge-info=;badges=;color=#FF0000;display-name=Maya_R;emotes=;id=abc;mod=0;room-id=1;subscriber=0;tmi-sent-ts=1;turbo=0;user-id=4242;user-type= :maya_r!maya_r@maya_r.tmi.twitch.tv PRIVMSG #mychannel :Texas');
  const sub = eventToAction({ chatter_user_id: '99', chatter_user_name: 'Sam', message: { text: 'A' } });
  const checks = [
    [Boolean(chat), 'parses PRIVMSG into an action'],
    [chat?.user?.id === '4242', 'keeps the numeric user id'],
    [chat?.user?.name === 'Maya_R', 'uses the display name'],
    [chat?.text === 'Texas', 'keeps the chat text'],
    [toAction('PING :tmi.twitch.tv') === null, 'ignores PING'],
    [toAction(':maya_r!maya_r@maya_r.tmi.twitch.tv JOIN #mychannel') === null, 'ignores JOIN'],
    [parseLine('@display-name=Bob;user-id=7 :bob!bob@bob.tmi.twitch.tv PRIVMSG #x :hi there :).').text === 'hi there :).', 'keeps colons in the message'],
    [toAction(':bob!bob@bob.tmi.twitch.tv PRIVMSG #x :A')?.user?.id === 'bob', 'falls back to the login when user-id is missing'],
    [sub?.type === 'chat' && sub.user.id === '99' && sub.user.name === 'Sam' && sub.text === 'A', 'maps EventSub chat events'],
    [eventToAction({ chatter_user_id: '1', message: { text: '' } }) === null, 'ignores empty EventSub messages'],
    [toAction('@badges=broadcaster/1,subscriber/0;user-id=1 :me!me@me.tmi.twitch.tv PRIVMSG #me :red')?.host === true, 'marks the streamer in IRC'],
    [eventToAction({ chatter_user_id: '1', broadcaster_user_id: '1', message: { text: 'red' } })?.host === true, 'marks the streamer in EventSub'],
    [!('host' in chat) && !('host' in sub), 'does not mark viewers'],
  ];
  let failed = 0;
  for (const [ok, label] of checks) { console.log(`${ok ? 'ok  ' : 'FAIL'} ${label}`); if (!ok) failed += 1; }
  if (failed) { console.error(`${failed} check(s) failed`); process.exit(1); }
  console.log('twitch bridge self-test passed');
}

async function main() {
  loadHostEnv();
  const args = process.argv.slice(2);
  if (args.includes('--self-test')) { selfTest(); return; }
  let channel = process.env.TWITCH_CHANNEL || '';
  let api = process.env.PACK_API || 'http://127.0.0.1:4135';
  let dry = false;
  let forceIrc = false;
  for (let i = 0; i < args.length; i += 1) {
    const a = args[i];
    if (a === '--channel' || a === '--user') channel = args[++i] || channel;
    else if (a.startsWith('--channel=')) channel = a.slice(10);
    else if (a.startsWith('--user=')) channel = a.slice(7);
    else if (a === '--api') api = args[++i] || api;
    else if (a.startsWith('--api=')) api = a.slice(6);
    else if (a === '--dry') dry = true;
    else if (a === '--irc') forceIrc = true;
    else if (a === '-h' || a === '--help') {
      console.log('Usage: node twitch-bridge.mjs --channel <twitch_channel> [--api http://127.0.0.1:4135] [--irc] [--dry]');
      console.log('       node twitch-bridge.mjs --self-test');
      console.log('Client ID: set TWITCH_CLIENT_ID in bridge/host.env to use EventSub; otherwise IRC is used.');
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

  const clientId = (process.env.TWITCH_CLIENT_ID || '').trim();
  if (clientId && !forceIrc) {
    try {
      await connectEventSub({ clientId, channel, api, dry, log });
      return;
    } catch (err) {
      log(`EventSub failed: ${err.message}`);
      log('Falling back to Twitch IRC chat.');
    }
  }
  await connect({ channel, api, dry, log });
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((err) => { console.error(err.message || err); process.exit(1); });
}
