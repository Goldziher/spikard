import spikard, { App } from "@spikard/node";
import * as root from "@spikard/node";
import service, { App as ServiceApp, Method, RouteBuilder } from "@spikard/node/service";

const app = new App();
console.log(
  JSON.stringify({
    typed: App === spikard.App,
    service: app.getServiceApp() instanceof ServiceApp,
    sameService: service.App === ServiceApp,
    method: Method.Get,
    builder: typeof RouteBuilder,
    names: Object.keys(root),
  }),
);
