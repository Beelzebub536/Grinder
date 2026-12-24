// Builds assets/mannequin.glb (the `rig builtin` model) from Quaternius' CC0 Universal Animation Library:
// keeps the body and skeleton, drops the 43 animations.
// node make-mannequin.mjs <UAL1_Standard.glb> <out.glb>
import { NodeIO } from '@gltf-transform/core';
import { prune } from '@gltf-transform/functions';

const io = new NodeIO();
const doc = await io.read(process.argv[2]);
for (const a of doc.getRoot().listAnimations()) {
  for (const s of a.listSamplers()) { s.getInput()?.dispose(); s.getOutput()?.dispose(); s.dispose(); }
  for (const c of a.listChannels()) c.dispose();
  a.dispose();
}
await doc.transform(prune());
await io.write(process.argv[3], doc);
const r = doc.getRoot();
console.log(`meshes ${r.listMeshes().length} skins ${r.listSkins().length} textures ${r.listTextures().length} animations ${r.listAnimations().length}`);
