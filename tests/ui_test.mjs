// End-to-end UI test with Playwright: loads real Windows binaries through the
// file picker, clicks through the icon/device/preview panes, switches
// language and takes screenshots for visual review.
import { chromium } from 'playwright';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
import fs from 'node:fs';

const BASE_URL = process.env.BASE_URL || 'http://127.0.0.1:8080/';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const samples = process.env.ICONVIEWER_SAMPLES
  ? path.resolve(process.env.ICONVIEWER_SAMPLES)
  : path.resolve(root, '../请看/需要测试的文件');
const outDir = path.join(root, 'tests/out');
fs.mkdirSync(outDir, { recursive: true });
try {
  fs.accessSync(samples);
} catch {
  console.error(`samples not found: ${samples}`);
  console.error('Set ICONVIEWER_SAMPLES to a folder containing explorer.exe, regedit.exe, ...');
  process.exit(0);
}

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1280, height: 860 } });
const errors = [];
page.on('console', (msg) => {
  if (msg.type() === 'error') errors.push(`console: ${msg.text()}`);
});
page.on('pageerror', (error) => errors.push(`pageerror: ${error.message}`));

const shot = (name) => page.screenshot({ path: path.join(outDir, name) });

await page.goto(BASE_URL);
await page.waitForFunction(() => document.getElementById('loadingOverlay').hidden, null, { timeout: 20000 });
await shot('ui-empty.png');

// ------------------------------------------------------------------ regedit
await page.setInputFiles('#fileInput', path.join(samples, 'regedit.exe'));
await page.waitForFunction(() => document.querySelectorAll('.icon-card').length === 7, null, { timeout: 20000 });
const status = await page.locator('#statusLine').innerText();
if (!status.includes('7 个图标')) throw new Error(`unexpected status: ${status}`);

if ((await page.locator('.icon-card canvas').first().evaluate((c) => c.width)) !== 128) {
  throw new Error('thumbnail canvas is not 128px (sharpness fix missing)');
}
const openTitle = await page.locator('#openBtn').getAttribute('title');
if (!openTitle.includes('.dll') || !openTitle.includes('.ico')) throw new Error('format tooltip missing');

await page.locator('.icon-card').first().click();
await page.waitForFunction(() => document.querySelectorAll('.device-row').length === 8, null, { timeout: 5000 });
const previewSize = await page.evaluate(() => {
  const c = document.getElementById('previewCanvas');
  return [c.width, c.height];
});
if (!previewSize[0] || !previewSize[1]) throw new Error('preview canvas did not render');
await shot('ui-regedit.png');

// the default Save action downloads the current device image as PNG
const [saveDownload] = await Promise.all([
  page.waitForEvent('download', { timeout: 10000 }),
  page.click('#saveBtn'),
]);
const savedPng = path.join(outDir, 'ui-save.png');
await saveDownload.saveAs(savedPng);
if (fs.readFileSync(savedPng).subarray(0, 4).toString('hex') !== '89504e47') {
  throw new Error('Save did not produce a PNG');
}
if (!saveDownload.suggestedFilename().endsWith('.png')) throw new Error('bad save filename');
console.log('saved:', saveDownload.suggestedFilename(), fs.statSync(savedPng).size, 'bytes');

await page.locator('#saveToggle').click();
await page.waitForSelector('#saveMenu:not([hidden])');
const [bmpDownload] = await Promise.all([
  page.waitForEvent('download', { timeout: 10000 }),
  page.locator('[data-save="bmp"]').click(),
]);
const savedBmp = path.join(outDir, 'ui-save.bmp');
await bmpDownload.saveAs(savedBmp);
if (fs.readFileSync(savedBmp).subarray(0, 2).toString() !== 'BM') {
  throw new Error('Save menu BMP did not produce a BMP');
}
if (!bmpDownload.suggestedFilename().endsWith('.bmp')) throw new Error('bad bmp filename');

// resizable panes -------------------------------------------------------
const detailsBefore = await page.locator('#detailsPane').boundingBox();
const handleH = await page.locator('#splitterH').boundingBox();
await page.mouse.move(handleH.x + handleH.width / 2, handleH.y + handleH.height / 2);
await page.mouse.down();
await page.mouse.move(handleH.x + handleH.width / 2, handleH.y - 70, { steps: 8 });
await page.mouse.up();
const detailsAfter = await page.locator('#detailsPane').boundingBox();
if (detailsAfter.height <= detailsBefore.height + 30) throw new Error('height splitter failed');

const devicesBefore = await page.locator('.devices-pane').boundingBox();
const handleV = await page.locator('#splitterV').boundingBox();
await page.mouse.move(handleV.x + handleV.width / 2, handleV.y + 40);
await page.mouse.down();
await page.mouse.move(handleV.x + handleV.width / 2 + 60, handleV.y + 40, { steps: 8 });
await page.mouse.up();
const devicesAfter = await page.locator('.devices-pane').boundingBox();
if (devicesAfter.width <= devicesBefore.width + 20) throw new Error('width splitter failed');
await shot('ui-splitters.png');
await page.locator('#splitterH').dblclick();
await page.locator('#splitterV').dblclick();

// pick the 256x256 frame (stored order puts it first) and preview it
await page.locator('.device-row').first().click();
await page.waitForFunction(() => {
  const c = document.getElementById('previewCanvas');
  return c.width === 256 && c.height === 256;
}, null, { timeout: 5000 });
await page.locator('#zoomBtn').click();
const actual = await page.locator('#previewBox').evaluate((el) => el.classList.contains('actual'));
if (!actual) throw new Error('1:1 toggle failed');
await shot('ui-regedit-1to1.png');
await page.locator('#zoomBtn').click();

// search filters the grid
await page.fill('#searchInput', '100');
await page.waitForFunction(() => document.querySelectorAll('.icon-card').length === 1, null, { timeout: 5000 });
await page.fill('#searchInput', '');
await page.waitForFunction(() => document.querySelectorAll('.icon-card').length === 7, null, { timeout: 5000 });

// device ordering + icon size
await page.selectOption('#orderSelect', 'sizeDesc');
await page.waitForFunction(() => document.querySelector('.device-row .device-size')?.textContent === '256×256');
await page.selectOption('#sizeSelect', '64');
const thumbSize = await page.locator('#iconScroll').evaluate((el) => getComputedStyle(el).getPropertyValue('--thumb-size').trim());
if (thumbSize !== '64px') throw new Error(`thumb size not applied: ${thumbSize}`);

// export the selected icon via the split menu
await page.locator('#exportToggle').click();
const [download] = await Promise.all([
  page.waitForEvent('download', { timeout: 10000 }),
  page.locator('[data-action="export-selected"]').click(),
]);
const exported = path.join(outDir, 'ui-export.ico');
await download.saveAs(exported);
if (!fs.statSync(exported).size) throw new Error('empty ico download');
console.log('downloaded:', download.suggestedFilename(), fs.statSync(exported).size, 'bytes');

const exportTitle = await page.locator('#exportBtn').getAttribute('title');
if (!exportTitle.includes('导出所选')) throw new Error(`unexpected export title: ${exportTitle}`);
const [defaultDownload] = await Promise.all([
  page.waitForEvent('download', { timeout: 10000 }),
  page.click('#exportBtn'),
]);
if (!defaultDownload.suggestedFilename().endsWith('.ico')) throw new Error('default export action failed');
await defaultDownload.saveAs(path.join(outDir, 'ui-export-default.ico'));

// language switch
await page.selectOption('#langSelect', 'en');
await page.waitForFunction(() => document.getElementById('openBtn').textContent.includes('Open file'));
if (!(await page.locator('#saveBtn').innerText()).includes('Save')) throw new Error('save split not localised');
if (!(await page.locator('#exportBtn').innerText()).includes('Export')) throw new Error('export split not localised');
await shot('ui-english.png');
await page.selectOption('#langSelect', 'zh');
await page.waitForFunction(() => document.getElementById('openBtn').textContent.includes('打开文件'));

// ------------------------------------------------------------ multi-file
await page.setInputFiles('#fileInput', path.join(samples, 'explorer.exe'));
await page.waitForFunction(() => document.querySelectorAll('.icon-card').length === 30, null, { timeout: 30000 });
const fileCount = await page.locator('.file-item').count();
if (fileCount !== 3) throw new Error(`expected 3 file rows, got ${fileCount}`);
await shot('ui-multi.png');

// remove the first file (regedit), leaving explorer
await page.locator('.file-item').nth(1).hover();
await page.locator('.file-item').nth(1).locator('.file-remove').click();
await page.waitForFunction(() => document.querySelectorAll('.icon-card').length === 23, null, { timeout: 10000 });

// empty state again
await page.click('#clearBtn');
await page.waitForFunction(() => document.querySelectorAll('.icon-card').length === 0, null, { timeout: 5000 });
const welcomeVisible = await page.locator('#emptyState').isVisible();
if (!welcomeVisible) throw new Error('welcome empty state missing');

// --------------------------------------------------- multi-select & shortcut
await page.setInputFiles('#fileInput', path.join(samples, 'regedit.exe'));
await page.waitForFunction(() => document.querySelectorAll('.icon-card').length === 7, null, { timeout: 20000 });
await page.locator('.icon-card').nth(0).click();
await page.locator('.icon-card').nth(1).click({ modifiers: ['Control'] });
if ((await page.locator('.icon-card.selected').count()) !== 2) throw new Error('ctrl-click multi-select failed');
if (!(await page.locator('#statusLine').innerText()).includes('已选 2 个图标')) throw new Error('multi-select status missing');
await page.keyboard.press('Control+A');
if ((await page.locator('.icon-card.selected').count()) !== 7) throw new Error('ctrl+A select-all failed');

// drag & drop the exported ico back into the page
const icoBase64 = fs.readFileSync(exported).toString('base64');
await page.evaluate((b64) => {
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i += 1) bytes[i] = bin.charCodeAt(i);
  const file = new File([bytes], 'dropped.ico', { type: 'image/x-icon' });
  const dt = new DataTransfer();
  dt.items.add(file);
  const opts = { dataTransfer: dt, bubbles: true, cancelable: true };
  window.dispatchEvent(new DragEvent('dragenter', opts));
  window.dispatchEvent(new DragEvent('dragover', opts));
  window.dispatchEvent(new DragEvent('drop', opts));
}, icoBase64);
await page.waitForFunction(() => document.querySelectorAll('.icon-card').length === 8, null, { timeout: 10000 });
if ((await page.locator('.file-item').count()) !== 3) throw new Error('dropped file did not appear in sidebar');
await shot('ui-multiselect.png');

// ------------------------------------------------------- MUI stub error path
await page.click('#clearBtn');
await page.setInputFiles('#fileInput', path.join(samples, 'shell32.dll'));
await page.waitForFunction(() => !document.getElementById('errorState').hidden, null, { timeout: 30000 });
const errorText = await page.locator('#errorState').innerText();
if (!errorText.includes('.mui')) throw new Error('MUI hint missing for shell32.dll');
if (!(await page.locator('.error-suggestion').innerText()).includes('shell32.dll.mui')) {
  throw new Error('MUI file suggestion missing');
}
if ((await page.locator('.icon-card').count()) !== 0) throw new Error('shell32 should have no icons');
await shot('ui-error.png');
await page.click('#clearBtn');
await page.waitForFunction(() => document.querySelectorAll('.icon-card').length === 0, null, { timeout: 5000 });

// ------------------------------------------------------------------ mobile
const mobile = await browser.newPage({ viewport: { width: 390, height: 844 } });
const mobileErrors = [];
mobile.on('pageerror', (error) => mobileErrors.push(error.message));
await mobile.goto(BASE_URL);
await mobile.waitForFunction(() => document.getElementById('loadingOverlay').hidden, null, { timeout: 20000 });
await mobile.setInputFiles('#fileInput', path.join(samples, 'notepad.exe'));
await mobile.waitForFunction(() => document.querySelectorAll('.icon-card').length === 4, null, { timeout: 20000 });
await mobile.locator('.icon-card').first().click();
await mobile.waitForFunction(() => document.querySelectorAll('.device-row').length > 0, null, { timeout: 5000 });
await mobile.screenshot({ path: path.join(outDir, 'ui-mobile.png'), fullPage: false });

await browser.close();

if (errors.length) {
  console.error('PAGE ERRORS:\n' + errors.join('\n'));
  process.exitCode = 1;
} else {
  console.log('UI TEST OK');
}
if (mobileErrors.length) {
  console.error('MOBILE ERRORS:\n' + mobileErrors.join('\n'));
  process.exitCode = 1;
}
