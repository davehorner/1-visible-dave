import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';

const source = await readFile(new URL('./cinema-demo/director.js', import.meta.url), 'utf8');
const adapter = await readFile(new URL('../crates/viewer/src/web_cinema.rs', import.meta.url), 'utf8');
const prefix = adapter.slice(adapter.indexOf('    const cues = []'), adapter.indexOf('    if (source ==='));
const compile = new Function('sequence', 'window', prefix + 'sequence(api);return cues;');
async function program(text = source, aspect = 1.6) {
  const { sequence } = await import('data:text/javascript;base64,' + Buffer.from(text).toString('base64'));
  return compile(sequence, { innerWidth: aspect * 1000, innerHeight: 1000 });
}

test('director demo compiles through production adapter with seven sections and a loop', async () => {
  const cues = await program();
  assert.equal(cues.filter(c => c.Caption).length, 7);
  const shots = cues.filter(c => c.Frame).map(c => c.Frame);
  assert.equal(shots.length, 23);
  assert.deepEqual(shots.slice(0,2).map(s=>s.view), ['skin','skin']);
  assert.equal(shots[2].view, 'scene');
  assert.equal(cues.at(-1), 'Loop');
  assert.deepEqual(new Set(shots.map(s => s.view)), new Set(['scene', 'dicom', 'cutaway', 'skin', 'skull', 'brain']));
  for (const shot of shots) {
    assert.ok(shot.duration >= 0 && shot.hold > 0);
    assert.ok(shot.movement.zoom >= .25 && shot.movement.zoom <= 3);
    assert.ok(shot.appearance.skinOpacity >= .5 && shot.appearance.skinOpacity <= 1);
    assert.deepEqual(Object.keys(shot.movement.models).sort(), ['brain', 'skin', 'skull']);
  }
});
test('single section preview excludes other sections and can run once', async () => {
  const cues = await program(source.replace('const onlySection = null;', "const onlySection = '04 / Travel through MRI';").replace('const loop = true;', 'const loop = false;'));
  assert.deepEqual(cues.filter(c => c.Caption).map(c => c.Caption), ['04 / Travel through MRI']);
  assert.equal(cues.filter(c => c.Frame).length, 6);
  assert.ok(!cues.includes('Loop'));
});
test('explosion adapts to portrait and reassembles before leaving the scene', async () => {
  for (const aspect of [.5, 1.6]) {
    const shots = (await program(source, aspect)).filter(c => c.Frame).map(c => c.Frame);
    const exploded = shots.find(s => s.name === 'Front-facing exploded layers');
    assert.equal(exploded.movement.models.skull.open_top, 1);
    assert.equal(exploded.movement.models.skin.position[1] > 100, aspect < .9);
    const assembled = shots.find(s => s.name === 'Skin encloses the anatomy');
    for (const pose of Object.values(assembled.movement.models)) {
      assert.deepEqual(pose.position, [0,0,0]);
      assert.equal(pose.open_top, 0);
      assert.equal(pose.scale, 1);
    }
  }
});
