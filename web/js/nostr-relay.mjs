// Nostr relay transport for Rudiment sync (issue 463).
//
// Relays are untrusted, replaceable storage. The shipped set has two primaries
// that hold the normal sync connection and eight fallbacks that are only
// dialled when a primary fails or a periodic verification needs them, so ten
// relays do not mean ten websockets. Publication succeeds as long as one relay
// accepts, and reads merge whatever the reachable relays return; a dead relay
// is skipped without ever surfacing an error to the player.
//
// The pool takes its WebSocket implementation and relay list as parameters so
// the fallback behaviour can be unit tested without the network.

export const RELAY_SET = Object.freeze([
  { url: 'wss://relay.damus.io', role: 'primary', operator: 'Damus' },
  { url: 'wss://nos.lol', role: 'primary', operator: 'nos' },
  { url: 'wss://relay.primal.net', role: 'fallback', operator: 'Primal' },
  { url: 'wss://relay.snort.social', role: 'fallback', operator: 'Snort' },
  { url: 'wss://relay.nostr.band', role: 'fallback', operator: 'Nostr Band' },
  { url: 'wss://nostr.wine', role: 'fallback', operator: 'Nostr Wine' },
  { url: 'wss://purplepag.es', role: 'fallback', operator: 'Purple Pages' },
  { url: 'wss://offchain.pub', role: 'fallback', operator: 'Offchain' },
  { url: 'wss://relay.nostr.bg', role: 'fallback', operator: 'Nostr.bg' },
  { url: 'wss://nostr.mom', role: 'fallback', operator: 'Nostr Mom' },
]);

const randomId = () => Math.random().toString(36).slice(2, 12);

class RelayConnection {
  constructor(url, { WebSocketImpl, timeoutMs }) {
    this.url = url;
    this.WebSocketImpl = WebSocketImpl;
    this.timeoutMs = timeoutMs;
    this.ws = null;
    this.ready = null;
    this.listeners = new Set();
  }

  open() {
    if (this.ws?.readyState === 1) return Promise.resolve();
    if (this.ready) return this.ready;
    this.ready = new Promise((resolve, reject) => {
      let settled = false;
      let socket;
      try {
        socket = new this.WebSocketImpl(this.url);
      } catch (error) {
        reject(error);
        return;
      }
      this.ws = socket;
      const timer = setTimeout(() => {
        if (settled) return;
        settled = true;
        try { socket.close(); } catch { /* already gone */ }
        reject(new Error(`Relay ${this.url} timed out.`));
      }, this.timeoutMs);
      const fail = error => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        reject(error instanceof Error ? error : new Error(String(error)));
      };
      socket.onopen = () => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        resolve();
      };
      socket.onerror = () => fail(new Error(`Relay ${this.url} failed.`));
      socket.onclose = () => {
        this.ws = null;
        this.ready = null;
        fail(new Error(`Relay ${this.url} closed.`));
        for (const listener of this.listeners) listener({ type: 'close' });
      };
      socket.onmessage = message => {
        let data;
        try { data = JSON.parse(message.data); } catch { return; }
        for (const listener of this.listeners) listener(data);
      };
    });
    this.ready.catch(() => { this.ready = null; });
    return this.ready;
  }

  listen(listener) {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  async publish(event) {
    await this.open();
    return new Promise(resolve => {
      const timer = setTimeout(() => { unsubscribe(); resolve(false); }, this.timeoutMs);
      const unsubscribe = this.listen(message => {
        if (message?.[0] !== 'OK' || message?.[1] !== event.id) return;
        clearTimeout(timer);
        unsubscribe();
        resolve(message[2] === true);
      });
      try {
        this.ws.send(JSON.stringify(['EVENT', event]));
      } catch {
        clearTimeout(timer);
        unsubscribe();
        resolve(false);
      }
    });
  }

  async query(filter) {
    await this.open();
    const subscription = randomId();
    return new Promise(resolve => {
      const events = [];
      let done = false;
      const finish = () => {
        if (done) return;
        done = true;
        clearTimeout(timer);
        unsubscribe();
        try { this.ws?.send(JSON.stringify(['CLOSE', subscription])); } catch { /* best effort */ }
        resolve(events);
      };
      const timer = setTimeout(finish, this.timeoutMs);
      const unsubscribe = this.listen(message => {
        if (message?.[0] === 'EVENT' && message?.[1] === subscription) events.push(message[2]);
        else if (
          (message?.[0] === 'EOSE' && message?.[1] === subscription)
          || (message?.[0] === 'CLOSED' && message?.[1] === subscription)
          || message?.[0] === 'close'
        ) finish();
      });
      try {
        this.ws.send(JSON.stringify(['REQ', subscription, filter]));
      } catch {
        finish();
      }
    });
  }

  close() {
    this.listeners.clear();
    try { this.ws?.close(); } catch { /* already closed */ }
    this.ws = null;
    this.ready = null;
  }
}

/**
 * Relay pool with primary-first publication/reading and lazy fallbacks.
 * Every method is failure-tolerant: callers get the usable result, never a
 * relay error, because losing sync must never disturb practice.
 */
export class RelayPool {
  constructor({ relays = RELAY_SET, WebSocketImpl = globalThis.WebSocket, timeoutMs = 8000 } = {}) {
    this.relays = relays;
    this.WebSocketImpl = WebSocketImpl;
    this.timeoutMs = timeoutMs;
    this.connections = new Map();
    this.lastPublish = { delivered: 0, relays: [] };
    this.lastRead = { relays: 0, events: 0 };
  }

  connection(relay) {
    const url = typeof relay === 'string' ? relay : relay.url;
    if (!this.connections.has(url)) {
      this.connections.set(url, new RelayConnection(url, { WebSocketImpl: this.WebSocketImpl, timeoutMs: this.timeoutMs }));
    }
    return this.connections.get(url);
  }

  byRole(role) {
    return this.relays.filter(relay => typeof relay === 'string' || relay.role === role);
  }

  async attemptPublish(relay, event) {
    try {
      const accepted = await this.connection(relay).publish(event);
      return accepted ? (typeof relay === 'string' ? relay : relay.url) : null;
    } catch {
      return null;
    }
  }

  /** Publish to primaries; only dial fallbacks when fewer than two accepted. */
  async publish(event) {
    let accepted = (await Promise.all(this.byRole('primary').map(relay => this.attemptPublish(relay, event)))).filter(Boolean);
    if (accepted.length < 2) {
      const fallback = (await Promise.all(this.byRole('fallback').map(relay => this.attemptPublish(relay, event)))).filter(Boolean);
      accepted = [...new Set([...accepted, ...fallback])];
    }
    this.lastPublish = { delivered: accepted.length, relays: accepted };
    return accepted;
  }

  async attemptQuery(relay, filter) {
    try {
      return await this.connection(relay).query(filter);
    } catch {
      return [];
    }
  }

  /** Read from primaries and merge; fall back only when they yielded nothing. */
  async query(filter) {
    const collect = async relays => {
      const lists = await Promise.all(relays.map(relay => this.attemptQuery(relay, filter)));
      const byId = new Map();
      for (const event of lists.flat()) if (event?.id) byId.set(event.id, event);
      return [...byId.values()];
    };
    let events = await collect(this.byRole('primary'));
    if (!events.length) events = await collect(this.byRole('fallback'));
    this.lastRead = { relays: this.relays.length, events: events.length };
    return events;
  }

  close() {
    for (const connection of this.connections.values()) connection.close();
    this.connections.clear();
  }
}
