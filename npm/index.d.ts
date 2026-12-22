import { DurableObject } from "cloudflare:workers";

export class Kiskadee extends DurableObject {}
export function kiskadee(config: string): ExportedHandler;
