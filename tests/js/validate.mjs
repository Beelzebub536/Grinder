// Khronos glTF-Validator: exit 1 on any error.
import { readFileSync } from 'node:fs';
import validator from 'gltf-validator';

const r = await validator.validateBytes(new Uint8Array(readFileSync(process.argv[2])));
for (const m of r.issues.messages.filter((m) => m.severity === 0)) console.error(m.code, m.pointer, m.message);
console.log(`errors ${r.issues.numErrors} warnings ${r.issues.numWarnings}`);
process.exit(r.issues.numErrors ? 1 : 0);
