setcps(0.3681178792317708)

const infinity = (n) => {
  if (n === 0) return 0
  const half = infinity(Math.floor(n / 2))
  return n % 2 === 0 ? -half : 1 + half
}

const pitchAt = (scale, degree) => {
  const register = Math.floor(degree / scale.length)
  const pitch = scale[degree - register * scale.length]
  return pitch.slice(0, -1) + (Number(pitch.slice(-1)) + register)
}

const grid = (cycles, steps, token) =>
  mini('<' + Array.from({ length: cycles }, (_, cycle) => {
    const bar = Array.from({ length: steps }, (_, step) => token(cycle * steps + step, step))
    return '[' + bar.join(' ') + ']'
  }).join(' ') + '>')

const euclidean = (pulses, steps) =>
  Array.from({ length: steps }, (_, step) => (step * pulses) % steps < pulses)

const melody = (cycles, rhythm, offset, scale) => {
  let hit = 0
  return grid(cycles, rhythm.length, (_, step) => {
    if (!rhythm[step]) return '~'
    const index = hit++
    return pitchAt(scale, infinity(index + offset))
  })
}

const bitParity = (n) => {
  let parity = 0
  for (; n; n &= n - 1) parity ^= 1
  return parity
}

const rudinShapiro = (n) => bitParity(n & (n >> 1))

const goldenSelection = (candidates, count) => {
  const phi = (1 + Math.sqrt(5)) / 2
  const remaining = [...candidates]
  const selected = new Set()
  for (let k = 1; k <= count; k++) {
    const phase = (k * phi) % 1
    const index = Math.floor(phase * remaining.length)
    selected.add(remaining.splice(index, 1)[0])
  }
  return selected
}

const cycles = 32
const leadSteps = 7
const leadRests = goldenSelection(Array.from({ length: cycles * leadSteps }, (_, index) => index), 44)
const leadNotes = grid(cycles, leadSteps, (index) =>
  leadRests.has(index) ? '~' : ['f#4', 'c#5'][rudinShapiro(index + 16)])
const highNotes = melody(cycles, euclidean(7, 10), 0, ['f#5', 'a5', 'b5', 'c#6', 'e6'])

const percussionCycle = (sample, steps) => '{' + sample + ' ~'.repeat(steps - 1) + '}%20'
const percussionLoops = [['rs', 7], ['lt', 13], ['ht', 23]]
  .map(([sample, steps]) => percussionCycle(sample, steps)).join(',')

const harmony = {
  fs: ['f#3,a3,c#4,g#4', 'f#1', 'c#2'],
  e: ['e3,g#3,b3,c#4', 'e2', 'b1'],
  d: ['d3,a3,c#4,f#4', 'd2', 'a1'],
  b: ['b2,f#3,a3,d4', 'b1', 'f#1'],
  cs: ['c#3,f#3,g#3,b3', 'c#2', 'g#1'],
  csAlt: ['c#3,f3,g#3,b3', 'c#2', 'g#1'],
  a: ['a2,e3,b3,c#4', 'a1', 'e2'],
  g: ['g2,d3,f#3,b3', 'g1', 'd2'],
}

const verseHarmony = 'fs e b cs fs d'
const buildHarmony = 'e fs d b csAlt fs d a'
const breakHarmony = 'cs d a b g'
const peakHarmony = 'd a e b d g cs csAlt fs'
const outroHarmony = 'd b cs fs'

const bar = (steps, hits) =>
  '[' + Array.from({ length: steps }, (_, step) => hits[step] ?? '~').join(' ') + ']'
const alternating = (bars) => mini('<' + bars.join(' ') + '>')
const progression = (keys, pair) =>
  alternating(keys.split(' ').flatMap((key) => pair(...harmony[key])))
const twice = (phrase) => [phrase, phrase]
const pads = (keys) => progression(keys, (chord) => twice('[' + chord + ']'))
const pulsedSub = (root, fifth) => [
  bar(10, { 0: root, 6: root }), bar(10, { 0: root, 7: fifth }),
]
const syncopatedSub = (root, fifth) => [
  bar(10, { 0: root, 3: root, 6: fifth }), bar(10, { 0: root, 4: root, 8: fifth, 9: root }),
]
const subs = (keys, pair = (root) => twice(bar(5, { 0: root }))) =>
  progression(keys, (_, root, fifth) => pair(root, fifth))

const alternatingLine = (pairs) => alternating(pairs.map((pair, cycle) => {
  const [a, b] = pair.split(' ')
  return bar(10, { 0: a, [5 + cycle % 2]: b })
}))
const answerLine = (phrases) => alternating(phrases.flatMap((phrase) => {
  const [a, b, c] = phrase.split(' ')
  return [bar(10, { 3: a, 6: b }), bar(10, { 1: c, 4: b })]
}))
const arpeggios = (chords) => alternating(chords.flatMap((chord) => {
  const [a, b, c, d] = chord.split(' ')
  return [bar(10, { 0: a, 2: b, 4: c, 7: d, 9: b }), bar(10, { 1: d, 2: c, 4: b, 6: a })]
}))

const introPad = note(pads('fs d')).s("triangle").gain(0.1413)
const hats = s("<[~ hh ~ hh [~ ho]] [hh ~ ~ [hh hh] ~] [~ hh hh ~ hh] [hh ~ ~ ho ~]>").gain(0.1463)
const leadInPad = note(pads('fs e')).s("triangle").gain(0.1413)
const lead = note(leadNotes).s("sine").gain(0.1995)
const leadInBass = note(subs('fs e')).s("sine").gain(0.2769)
const versePad = note(pads(verseHarmony)).s("triangle").gain(0.1413)
const verseBass = note(subs(verseHarmony, pulsedSub)).s("sine").gain(0.2769)
const kick = s("<[bd ~ ~ ~ bd] [bd ~ ~ bd ~] [bd ~ ~ ~ [~ bd]]>").gain(0.4125)
const kickFill = s("[bd ~ ~ bd ~ ~ bd bd ~ bd]").gain(0.4125)
const hatsFill = s("[hh hh hh hh hh hh hh hh hh ho]").gain(0.1463)
const bridgePad = note(pads('cs d b')).s("triangle").gain(0.1413)
const bridgeLine = note(alternatingLine(['g#4 f#5', 'c#5 b4', 'f#4 c#5', 'e5 a4', 'd5 a4', 'c#5 f#4'])).s("sine").gain(0.1585)
const buildPad = note(pads(buildHarmony)).s("triangle").gain(0.1413)
const buildBass = note(subs(buildHarmony, pulsedSub)).s("sine").gain(0.2769)
const snare = s("<[~ ~ sd ~ ~] [~ ~ sd ~ rs] [~ ~ ~ sd ~]>").gain(0.2319)
const buildLine = note(answerLine([
  'g#4 b4 c#5', 'a4 c#5 g#4', 'f#4 a4 c#5', 'd5 f#4 a4', 'f4 g#4 b4', 'a4 c#5 g#4', 'f#4 a4 c#5', 'e4 a4 b4',
])).s("sine").gain(0.1585)
const percussion = s(mini(percussionLoops)).gain(0.1259)
const snareFill = s("[~ ~ ~ ~ sd ~ sd [sd sd] sd sd]").gain(0.2319)
const breakPad = note(pads(breakHarmony)).s("triangle").gain(0.1413)
const breakBass = note(subs(breakHarmony)).s("sine").gain(0.2769)
const breakLine = note(alternatingLine([
  'g#4 f#5', 'c#5 b4', 'f#4 c#5', 'e5 a4', 'e4 b4', 'c#5 a4', 'd5 a4', 'c#5 f#4', 'b4 f#5', 'a4 d5',
])).s("sine").gain(0.1585)
const highLead = note(highNotes).s("sine").gain(0.0891)
const peakPad = note(pads(peakHarmony)).s("triangle").gain(0.1413)
const peakBass = note(subs(peakHarmony, syncopatedSub)).s("sine").gain(0.2769)
const peakKick = s("<[bd ~ ~ [~ bd] ~ ~ bd ~ ~ ~] [bd ~ ~ ~ ~ ~ [~ bd] ~ bd ~] [bd ~ bd ~ ~ ~ ~ [~ bd] ~ ~]>").gain(0.4125)
const peakSnare = s("<[~ ~ sd ~ ~] [~ ~ sd ~ [~ rs]] [~ ~ sd ~ [sd ~]] [~ [~ rs] sd ~ sd]>").gain(0.2319)
const peakHats = s("<[hh hh ~ hh hh ~ [hh hh] hh ~ ho] [hh ~ hh hh ~ hh hh ~ [hh hh hh] ho] [hh hh hh ~ hh hh ~ hh ho ~]>").gain(0.1463)
const peakLine = note(arpeggios([
  'f#4 a4 c#5 e5', 'e4 a4 b4 c#5', 'g#4 b4 c#5 e5', 'd5 f#4 a4 c#5',
  'f#4 a4 c#5 e5', 'b4 d5 f#5 a4', 'g#4 b4 f#5 c#5', 'f4 g#4 b4 c#5', 'a4 c#5 g#4 e5',
])).s("sine").gain(0.1585)
const openHats = s("<[~ ho ~ ~ ~] [~ ~ ~ ho ~] [~ ho ~ ho ~] [~ ~ ho ~ ~]>").gain(0.0708)
const peakSnareFill = s("[sd ~ sd ~ sd sd [sd sd] sd sd sd]").gain(0.2319)
const outroPad = note(pads(outroHarmony)).s("triangle").gain(0.1413)
const outroBass = note(subs(outroHarmony, pulsedSub)).s("sine").gain(0.2769)
const outroLine = note(answerLine(['f#4 a4 c#5', 'd5 f#4 a4', 'g#4 b4 f#5', 'a4 c#5 g#4'])).s("sine").gain(0.1585)
const closingPad = note(pads('d fs fs')).s("triangle").gain(0.1413)
const closingBass = note(subs('d fs fs')).s("sine").gain(0.2769)

stack(
  arrange(
    [4, stack(introPad, hats)],
    [4, stack(leadInPad, hats, lead, leadInBass).early(4)],
    [11, stack(lead, versePad, verseBass, kick, hats).early(8)],
    [1, stack(lead, versePad, verseBass, kickFill, hatsFill).early(19)],
    [6, stack(bridgePad, hats, bridgeLine).early(20)],
    [15, stack(lead, buildPad, buildBass, kick, snare, hats, buildLine, percussion).early(26)],
    [1, stack(lead, buildPad, buildBass, kick, snareFill, hats, buildLine, percussion).early(41)],
    [10, stack(lead, breakPad, breakBass, hats, breakLine, highLead).early(42)],
    [17, stack(lead, peakPad, peakBass, peakKick, peakSnare, peakHats, peakLine, highLead, percussion, openHats).early(52)],
    [1, stack(lead, peakPad, peakBass, peakKick, peakSnareFill, peakHats, peakLine, highLead, percussion, openHats).early(69)],
    [8, stack(lead, outroPad, outroBass, hats, outroLine).early(70)],
    [6, stack(lead, closingPad, closingBass).early(78)],
  ),
  s("cr").slow(84).late(8).clip(0.000595238).gain(0.0354),
  s("cr").slow(84).late(26).clip(0.000595238).gain(0.0425),
  note("c#5").s("sine").slow(84).late(41.8).clip(0.001190476).gain(0.1596),
  s("cr").slow(84).late(52).clip(0.000595238).gain(0.0602),
  s("cr").slow(84).late(61).clip(0.000595238).gain(0.0496),
  note("f#5").s("sine").slow(84).late(69.79999999999998).clip(0.001190476).gain(0.1268),
  s("cr").slow(84).late(70).clip(0.000595238).gain(0.0425),
  note("f#4").s("sine").slow(84).late(83).clip(0.009523810).gain(0.1109)
)
