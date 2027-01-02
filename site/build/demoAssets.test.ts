import { createHash } from 'node:crypto';
import { readdirSync, readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { DEMO_MEDIA } from '../src/content/landing/media.ts';
import { DEMO_IDS } from '../src/domain/demo.ts';
import { SITE_BASE, sitePath } from '../src/domain/site.ts';

const directory = new URL('../public/assets/demos/', import.meta.url);
const durations = { hero: 12, spread: 5, zoom: 4, resume: 8 };

function read(path: string) {
  return readFileSync(new URL(`../public/${path}`, import.meta.url));
}

it('ships exactly the files referenced by the complete manifest', () => {
  expect(Object.keys(DEMO_MEDIA).sort()).toEqual([...DEMO_IDS].sort());
  const paths = Object.values(DEMO_MEDIA).flatMap(({ poster, mp4, webm }) => [poster, mp4, webm]);
  expect(
    readdirSync(directory)
      .map((file) => `assets/demos/${file}`)
      .sort(),
  ).toEqual(paths.sort());
});

it('matches every file to its approved provenance digest', () => {
  const record = readFileSync(
    new URL('../src/content/landing/media.provenance.md', import.meta.url),
    'utf8',
  );
  const rows = record
    .replaceAll('`', '')
    .split('\n')
    .map((line) => line.split('|').map((cell) => cell.trim()));
  for (const file of readdirSync(directory)) {
    const hashes = rows.filter((row) => row[1] === file).map((row) => row[3]);
    const data = readFileSync(new URL(file, directory));
    const digest = createHash('sha256').update(data).digest('hex');
    expect(hashes, file).toEqual([digest]);
  }
});

function posterSize(data: Buffer, png: boolean) {
  if (png) {
    expect(data.toString('hex', 0, 8)).toBe('89504e470d0a1a0a');
    expect(data.toString('ascii', 12, 16)).toBe('IHDR');
    return [data.readUInt32BE(16), data.readUInt32BE(20)];
  }
  expect(data.readUInt16BE(0)).toBe(0xffd8);
  let offset = 2;
  while (offset < data.length && data[offset] === 0xff) {
    const marker = data.readUInt8(offset + 1);
    offset += 2;
    if (marker === 0xc0 || marker === 0xc2) {
      return [data.readUInt16BE(offset + 5), data.readUInt16BE(offset + 3)];
    }
    if (marker === 0xda) break;
    offset += data.readUInt16BE(offset);
  }
  throw new Error('Missing JPEG frame header');
}

// Only the short box headers and version-zero movie headers used by these clips.
function box(data: Buffer, name: string): Buffer {
  const matches: Buffer[] = [];
  for (let offset = 0; offset < data.length; ) {
    const end = offset + data.readUInt32BE(offset);
    if (end < offset + 8 || end > data.length) throw new Error('Invalid MP4 box');
    if (data.toString('ascii', offset + 4, offset + 8) === name) {
      matches.push(data.subarray(offset + 8, end));
    }
    offset = end;
  }
  if (matches.length !== 1) throw new Error(`Expected one ${name} box`);
  return matches[0];
}

function mp4Info(data: Buffer) {
  const movie = box(data, 'moov');
  const header = box(movie, 'mvhd');
  expect(header[0]).toBe(0);
  const track = box(movie, 'trak');
  const samples = box(box(box(track, 'mdia'), 'minf'), 'stbl');
  const descriptions = box(samples, 'stsd');
  expect(descriptions.readUInt32BE(4)).toBe(1);
  const video = box(descriptions.subarray(8), 'avc1');
  return {
    width: video.readUInt16BE(24),
    height: video.readUInt16BE(26),
    seconds: header.readUInt32BE(16) / header.readUInt32BE(12),
    frames: box(samples, 'stsz').readUInt32BE(8),
  };
}

function vintLength(firstByte: number) {
  // Count leading zero bits in the first byte, then include the marker bit.
  return Math.clz32(firstByte) - 24 + 1;
}

// EBML IDs retain the leading length bit. Sizes discard it.
function element(data: Buffer, id: number): Buffer {
  let match: Buffer | undefined;
  for (let offset = 0; offset < data.length; ) {
    const idBytes = vintLength(data.readUInt8(offset));
    const key = data.readUIntBE(offset, idBytes);
    offset += idBytes;
    const sizeBytes = vintLength(data.readUInt8(offset));
    if (sizeBytes > 8) throw new Error('Invalid EBML size');
    let size = data.readUInt8(offset++) & (0xff >> sizeBytes);
    for (let i = 1; i < sizeBytes; i++) size = size * 256 + data.readUInt8(offset++);
    if (offset + size > data.length) throw new Error('Truncated EBML element');
    if (key === id) {
      if (match) throw new Error(`Duplicate EBML element ${id}`);
      match = data.subarray(offset, offset + size);
    }
    offset += size;
  }
  if (!match) throw new Error(`Missing EBML element ${id}`);
  return match;
}

function uint(data: Buffer, id: number) {
  const bytes = element(data, id);
  return bytes.readUIntBE(0, bytes.length);
}

function webmInfo(data: Buffer) {
  const segment = element(data, 0x18538067);
  const info = element(segment, 0x1549a966);
  const duration = element(info, 0x4489).readDoubleBE();
  const scale = uint(info, 0x2ad7b1);
  const track = element(element(segment, 0x1654ae6b), 0xae);
  const video = element(track, 0xe0);
  return {
    codec: element(track, 0x86).toString(),
    width: uint(video, 0xb0),
    height: uint(video, 0xba),
    seconds: (duration * scale) / 1e9,
  };
}

for (const id of DEMO_IDS) {
  const media = DEMO_MEDIA[id];
  const { width, height, seconds } = media;
  const hero = id === 'hero';

  it(`${id} uses the approved frame, duration and base-relative paths`, () => {
    expect(media.id).toBe(id);
    expect([width, height]).toEqual(hero ? [1800, 1268] : [1280, 792]);
    expect(seconds).toBe(durations[id]);
    const paths = [media.poster, media.mp4, media.webm];
    const expected = [hero ? 'png' : 'jpg', 'mp4', 'webm'].map(
      (ext) => `assets/demos/${id}.${ext}`,
    );
    expect(paths).toEqual(expected);
    expect(paths.map(sitePath)).toEqual(expected.map((path) => SITE_BASE + path));
  });

  it(`${id} poster matches the video frame size`, () => {
    expect(posterSize(read(media.poster), hero)).toEqual([width, height]);
  });

  it(`${id} MP4 has one AVC track with the expected size, duration and frame count`, () => {
    const frames = seconds * (hero ? 30 : 24);
    expect(mp4Info(read(media.mp4))).toEqual({ width, height, seconds, frames });
  });

  it(`${id} WebM has one VP9 track with the expected size and duration`, () => {
    expect(webmInfo(read(media.webm))).toEqual({ codec: 'V_VP9', width, height, seconds });
  });
}
