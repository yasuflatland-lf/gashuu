import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { readingImages } from '../src/testing/readingImages.ts';

function jpegDimensions(data: Buffer) {
  if (data.readUInt16BE(0) !== 0xffd8) throw new Error('Expected a JPEG');
  let offset = 2;
  while (offset < data.length && data[offset] === 0xff) {
    while (data[offset] === 0xff) offset++;
    const marker = data.readUInt8(offset++);
    if (marker === 0xda || marker === 0xd9) break;
    const length = data.readUInt16BE(offset);
    if (length < 2) break;
    // SOF markers exclude the Huffman table, JPEG extension and arithmetic coding markers.
    if (marker >= 0xc0 && marker <= 0xcf && ![0xc4, 0xc8, 0xcc].includes(marker)) {
      return { width: data.readUInt16BE(offset + 5), height: data.readUInt16BE(offset + 3) };
    }
    offset += length;
  }
  throw new Error('Missing JPEG frame header');
}

for (const [file, width, height] of Object.values(readingImages)) {
  it(`${file} matches the rendered reading image dimensions`, () => {
    const data = readFileSync(new URL(`../public/assets/${file}`, import.meta.url));
    expect(jpegDimensions(data)).toEqual({ width, height });
  });
}
