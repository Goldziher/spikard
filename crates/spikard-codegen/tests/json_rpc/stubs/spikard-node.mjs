// What a generated JSON-RPC project uses of `@spikard/node`, without a server.
export class App {
  handlers = {};

  post(path, _options, handler) {
    this.handlers[path] = handler;
  }
}
