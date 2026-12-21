// The first import of setup.ts: refuses a machine the tests must not run on
// (machine.ts) as it is evaluated, before any other module of a test file,
// so a later top-level write in one of them cannot run before the check.

import { assertTestMachine } from "./machine";

assertTestMachine();
