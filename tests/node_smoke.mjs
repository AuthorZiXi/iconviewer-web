// Load the wasm module directly (no wasm-bindgen glue) and exercise the ABI
// against the sample files, writing real export artifacts for inspection.
import { readFile, writeFile, mkdir, access } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const samples = process.env.ICONVIEWER_SAMPLES
  ? path.resolve(process.env.ICONVIEWER_SAMPLES)
  : path.resolve(root, '../请看/需要测试的文件');

try {
  await access(samples);
} catch {
  console.log(`samples not found: ${samples}`);
  console.log('Set ICONVIEWER_SAMPLES to a folder containing explorer.exe, regedit.exe, ...');
  process.exit(0);
}

const wasmBytes = await readFile(path.join(root, 'web/iconviewer.wasm'));
const { instance } = await WebAssembly.instantiate(wasmBytes, {});
const w = instance.exports;

const enc = new TextEncoder();
const dec = new TextDecoder();

function readOut(len) {
  const ptr = w.iv_out_ptr();
  return new Uint8Array(w.memory.buffer, ptr, len).slice();
}

function addFile(name, data) {
  const nameBytes = enc.encode(name);
  const np = w.iv_alloc(nameBytes.length);
  const dp = w.iv_alloc(data.length);
  new Uint8Array(w.memory.buffer, np, nameBytes.length).set(nameBytes);
  new Uint8Array(w.memory.buffer, dp, data.length).set(data);
  const index = w.iv_add_file(np, nameBytes.length, dp, data.length);
  w.iv_free(np, nameBytes.length);
  w.iv_free(dp, data.length);
  return index;
}

await mkdir(new URL('./out', import.meta.url), { recursive: true });

const sampleNames = ['explorer.exe', 'notepad.exe', 'regedit.exe', 'shell32.dll'];
for (const name of sampleNames) {
  const data = await readFile(path.join(samples, name));
  addFile(name, data);
}

const jsonLen = w.iv_files_json();
const meta = JSON.parse(dec.decode(readOut(jsonLen)));
console.log('files:', meta.files.map((f) => `${f.name}:${f.icons.length}${f.error ? '!' + f.error : ''}`).join(' '));
console.log('totals:', meta.totalIcons, meta.totalImages);

if (meta.totalIcons < 30) throw new Error('unexpected icon count');

// thumbnails (128px, generated from the sharpest source frame)
const thumbs = w.iv_thumbnails(0, 128);
if (!thumbs) throw new Error('no thumbnails');
if (thumbs !== meta.files[0].icons.length * 128 * 128 * 4) {
  throw new Error(`unexpected thumbnail buffer: ${thumbs}`);
}
console.log('thumb bytes:', thumbs);

// exports from regedit (index 2)
const pngLen = w.iv_export_image(2, 0, 0, 0, 0xffffff);
await writeFile(new URL('./out/regedit_0.png', import.meta.url), readOut(pngLen));
const bmpLen = w.iv_export_image(2, 0, 0, 1, 0xffffff);
await writeFile(new URL('./out/regedit_0.bmp', import.meta.url), readOut(bmpLen));
const icoLen = w.iv_export_icon(2, 0);
await writeFile(new URL('./out/regedit_0.ico', import.meta.url), readOut(icoLen));
const zipLen = w.iv_export_zip(-1, 1);
await writeFile(new URL('./out/all_icons.zip', import.meta.url), readOut(zipLen));
console.log('export sizes:', pngLen, bmpLen, icoLen, zipLen);

// remove a file and ensure indices shift correctly
const before = JSON.parse(dec.decode(readOut(w.iv_files_json()))).files.length;
w.iv_remove_file(0);
const after = JSON.parse(dec.decode(readOut(w.iv_files_json()))).files.length;
console.log('remove file:', before, '->', after);
if (after !== before - 1) throw new Error('remove failed');
console.log('SMOKE OK');
