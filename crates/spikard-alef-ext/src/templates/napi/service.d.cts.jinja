/**
 * Types of the low-level service API, exported by `@spikard/node/service`.
 *
 * Its handlers take the request and return the response in their wire form, with snake_case names.
 * Prefer the typed `App` of `@spikard/node`.
 */

import { Method, RouteBuilder as NativeRouteBuilder } from "./index";
import type { JsonValue } from "./index";

export { Method };

/** Builder for defining a route. `./index` omits its constructor, so TypeScript would assume one without arguments. */
export declare class RouteBuilder extends NativeRouteBuilder {
  /** Create a new builder for the provided HTTP method and path. */
  constructor(method: Method, path: string);
}

/** Request in the wire form the Rust core sends. */
export interface RawRequest {
  path_params: Record<string, string>;
  query_params: JsonValue;
  /** Parameters converted by the route's parameter schema; `null` without one. */
  validated_params: Record<string, JsonValue> | null;
  raw_query_params: Record<string, string[]>;
  body: JsonValue;
  /** Bytes of the request body. */
  raw_body: number[] | null;
  /** Headers by lower-case name. The values of a repeated header are joined. */
  headers: Record<string, string>;
  /** Every value of each header. */
  headers_multi: Record<string, string[]>;
  cookies: Record<string, string>;
  method: string;
  path: string;
  /** Claims of the verified JWT; `null` without JWT authentication. */
  claims: Record<string, JsonValue> | null;
  /** Request ID; `null` when request IDs are off. */
  request_id: string | null;
}

/** Response in the wire form the Rust core reads. */
export interface RawResponse {
  status_code: number;
  content?: unknown;
  headers?: Record<string, string>;
}

/** Raw handler. The first argument is an error of the native call, or `null`. */
export type RawHandler = (error: Error | null, request: RawRequest) => RawResponse | Promise<RawResponse>;

/** Registers the handler it is called with, and returns it. */
export type RegisterHandler = <Fn extends RawHandler>(handler: Fn) => Fn;

/** Low-level application: routes take a `RouteBuilder` or a path, and a raw handler. */
export declare class App {
  static new(): App;
  constructor();
  /** Set the server configuration, in the snake_case form of the Rust `ServerConfig`. */
  config(config: Record<string, unknown>): this;
  route(builder: RouteBuilder): RegisterHandler;
  registerRoute(builder: RouteBuilder, handler: RawHandler): this;
  get(path: string, handler: RawHandler): this;
  get(path: string): RegisterHandler;
  post(path: string, handler: RawHandler): this;
  post(path: string): RegisterHandler;
  put(path: string, handler: RawHandler): this;
  put(path: string): RegisterHandler;
  patch(path: string, handler: RawHandler): this;
  patch(path: string): RegisterHandler;
  delete(path: string, handler: RawHandler): this;
  delete(path: string): RegisterHandler;
  head(path: string, handler: RawHandler): this;
  head(path: string): RegisterHandler;
  options(path: string, handler: RawHandler): this;
  options(path: string): RegisterHandler;
  connect(path: string, handler: RawHandler): this;
  connect(path: string): RegisterHandler;
  trace(path: string, handler: RawHandler): this;
  trace(path: string): RegisterHandler;
  run(): Promise<void>;
  into_router(): void;
}
