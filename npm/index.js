import Worker from "./build/index.js";

export function kiskadee(config) {
  globalThis.__kiskadee_config = config;
  Worker.prototype.check(config);
  return Worker;
}
