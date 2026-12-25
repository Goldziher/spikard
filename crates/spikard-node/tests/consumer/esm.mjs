import spikard, { App, Method } from "@spikard/node";
import service, { App as ServiceApp, RouteBuilder } from "@spikard/node/service";

const app = new App();
console.log(
  JSON.stringify({
    typed: App === spikard.App,
    service: app.getServiceApp() instanceof ServiceApp,
    sameService: service.App === ServiceApp,
    method: Method.Get,
    builder: typeof RouteBuilder,
  }),
);
