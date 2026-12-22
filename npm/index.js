import { DurableObject } from "cloudflare:workers";
import Monitor from "./build/index.js";

export class Kiskadee extends DurableObject {
  fetch(request) {
    return new Monitor(this.ctx, this.env).fetch(request);
  }

  check(scheduledTime, cron) {
    return new Monitor(this.ctx, this.env).scheduled({ scheduledTime, cron });
  }
}

export function kiskadee(config) {
  globalThis.__kiskadee_config = config;
  Monitor.prototype.check(config);
  const monitor = (env) => env.KISKADEE.getByName("main");
  return {
    fetch: (request, env) => monitor(env).fetch(request),
    scheduled: (event, env) => monitor(env).check(event.scheduledTime, event.cron),
  };
}
