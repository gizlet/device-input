// gizlet-input: Gizlet's keyboard and controller mapping for the web.
// Served at https://gizlet.io/sdk/input/1.js (and an immutable address per
// release). The gizlet.io player uses the host side; games use `guest()`.
export { connectFrame, createHost, PROTOCOL, readGamepad } from "./host.js";
export { guest } from "./guest.js";
export {
  BUTTONS, defaultConfig, isReserved, KEYS, parseConfig, POSITIONS, RESERVED, resolve, swapAB, TARGETS, toFile,
} from "./rules.js";
