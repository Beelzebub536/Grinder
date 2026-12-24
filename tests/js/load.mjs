// Parse a GLB with three.js GLTFLoader; exit 1 unless it has animations with events in userData.
import { readFileSync } from 'node:fs';
import { GLTFLoader } from 'three/examples/jsm/loaders/GLTFLoader.js';

const buf = readFileSync(process.argv[2]);
const ab = buf.buffer.slice(buf.byteOffset, buf.byteOffset + buf.byteLength);
new GLTFLoader().parse(ab, '', (gltf) => {
  const a = gltf.animations;
  if (!a.length || !a[0].userData.events) { console.error('missing animations or events'); process.exit(1); }
  console.log(`ok ${a.length} clips, ${a[0].tracks.length} tracks, events ${JSON.stringify(a[0].userData.events)}`);
}, (e) => { console.error(e); process.exit(1); });
