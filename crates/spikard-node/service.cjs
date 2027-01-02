// Auto-generated service API class

const { ServerConfig } = require("./index");
const { App: NativeApp, Method, RouteBuilder } = require("./index");
const { appIntoRouter, appRun } = require("./index");
/**
 * Spikard application builder.
 */
class App {
  _app;
  _config;

  /**
   * Create a new App instance.
   */
  static new() {
    return new App();
  }
  /**
   * Create a new application with the default server configuration.
   */
  constructor() {
    this._app = new NativeApp();
  }
  /**
   * Set the server configuration, which replaces the one that the application had.
   *
   * The hooks registered on the application stay. They run after those of [`ServerConfig
   */
  config(config) {
    this._config = config;
    this._app.config(JSON.stringify(config));

    return this;
  }
  /**
   * Register a route using the provided builder and handler function.
   *
   * # Errors
   *
   * Returns an error if route construction fails, if a schema of the builder cannot be serialized to JSON,
   * or if the route has tool metadata that is not valid or that the route cannot carry. Two routes with the same
   * tool name are an error when the router is built.
   */
  route(builder) {
    return (fn) => {
      this._app.route(builder, fn);
      return fn;
    };
  }
  /**
   * Register a route callback directly.
   */
  registerRoute(builder, handler) {
    this._app.route(builder, handler);
    return this;
  }
  /**
   * Register a GET route at the given path.
   */
  get(path, handler) {
    const builder = RouteBuilder.new(Method.Get, path);
    if (handler !== undefined) {
      this._app.get(path, handler);
      return this;
    }
    return (fn) => {
      this._app.get(path, fn);
      return fn;
    };
  }
  /**
   * Register a POST route at the given path.
   */
  post(path, handler) {
    const builder = RouteBuilder.new(Method.Post, path);
    if (handler !== undefined) {
      this._app.post(path, handler);
      return this;
    }
    return (fn) => {
      this._app.post(path, fn);
      return fn;
    };
  }
  /**
   * Register a PUT route at the given path.
   */
  put(path, handler) {
    const builder = RouteBuilder.new(Method.Put, path);
    if (handler !== undefined) {
      this._app.put(path, handler);
      return this;
    }
    return (fn) => {
      this._app.put(path, fn);
      return fn;
    };
  }
  /**
   * Register a PATCH route at the given path.
   */
  patch(path, handler) {
    const builder = RouteBuilder.new(Method.Patch, path);
    if (handler !== undefined) {
      this._app.patch(path, handler);
      return this;
    }
    return (fn) => {
      this._app.patch(path, fn);
      return fn;
    };
  }
  /**
   * Register a DELETE route at the given path.
   */
  delete(path, handler) {
    const builder = RouteBuilder.new(Method.Delete, path);
    if (handler !== undefined) {
      this._app.delete(path, handler);
      return this;
    }
    return (fn) => {
      this._app.delete(path, fn);
      return fn;
    };
  }
  /**
   * Register a HEAD route at the given path.
   */
  head(path, handler) {
    const builder = RouteBuilder.new(Method.Head, path);
    if (handler !== undefined) {
      this._app.head(path, handler);
      return this;
    }
    return (fn) => {
      this._app.head(path, fn);
      return fn;
    };
  }
  /**
   * Register an OPTIONS route at the given path.
   */
  options(path, handler) {
    const builder = RouteBuilder.new(Method.Options, path);
    if (handler !== undefined) {
      this._app.options(path, handler);
      return this;
    }
    return (fn) => {
      this._app.options(path, fn);
      return fn;
    };
  }
  /**
   * Register a CONNECT route at the given path.
   */
  connect(path, handler) {
    const builder = RouteBuilder.new(Method.Connect, path);
    if (handler !== undefined) {
      this._app.connect(path, handler);
      return this;
    }
    return (fn) => {
      this._app.connect(path, fn);
      return fn;
    };
  }
  /**
   * Register a TRACE route at the given path.
   */
  trace(path, handler) {
    const builder = RouteBuilder.new(Method.Trace, path);
    if (handler !== undefined) {
      this._app.trace(path, handler);
      return this;
    }
    return (fn) => {
      this._app.trace(path, fn);
      return fn;
    };
  }
  /**
   * Run the HTTP server using the configured routes.
   *
   * Emits one `info` event, `server started`, with the bound address, the port and
   * `route_count`. An SSE route, a WebSocket route and an attached Axum router count as one
   * route each. The application installs the `tracing` subscriber; without one the event is
   * discarded.
   *
   * SIGINT and SIGTERM stop the server, unless [`ServerConfig
   *
   * # Errors
   *
   * Returns an error if server construction or execution fails, or if two routes have the same tool name.
   */
  async run(signal) {
    return await this._app.nativeRun(signal);
  }
  /**
   * Build the application, with every route inside the request pipeline, without serving it.
   *
   * With the feature `unstable-axum`, `AppService
   *
   * # Errors
   *
   * Returns an error if server or router construction fails, or if two routes have the same tool name.
   */
  into_router() {
    return this._app.nativeIntoRouter();
  }
}

module.exports = { App, Method, RouteBuilder };
