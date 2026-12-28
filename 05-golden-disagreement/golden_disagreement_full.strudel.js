setcps(0.5174357096354166)

const infinity = (n) => {
  if (n === 0) return 0
  const half = infinity(Math.floor(n / 2))
  return n % 2 === 0 ? -half : 1 + half
}

const pitchAt = (scale, degree, octaveShift = 0) => {
  const register = Math.floor(degree / scale.length)
  const pitch = scale[degree - register * scale.length]
  return pitch.slice(0, -1) + (Number(pitch.slice(-1)) + register + octaveShift)
}

const grid = (cycles, steps, token) =>
  mini('<' + Array.from({ length: cycles }, (_, cycle) => {
    const bar = Array.from({ length: steps }, (_, step) => token(cycle * steps + step, step))
    return '[' + bar.join(' ') + ']'
  }).join(' ') + '>')

const euclidean = (pulses, steps) =>
  Array.from({ length: steps }, (_, step) => (step * pulses) % steps < pulses)

const melody = (cycles, rhythm, offset, scale, octaveShift = () => 0) => {
  let hit = 0
  return grid(cycles, rhythm.length, (_, step) => {
    if (!rhythm[step]) return '~'
    const index = hit++
    return pitchAt(scale, infinity(index + offset), octaveShift(index))
  })
}

const cycleMask = (cycles, enabled) =>
  mini('<' + Array.from({ length: cycles }, (_, cycle) => Number(enabled(cycle))).join(' ') + '>')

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

const cycles = 114
const leadPulses = 8
const hatSteps = 18
const indices = (length) => Array.from({ length }, (_, index) => index)
const ePhrygian = ['e4', 'f4', 'g4', 'a4', 'b4', 'c5', 'd5']
const octaveHits = goldenSelection(indices(cycles * leadPulses), 170)
const leadNotes = melody(cycles, euclidean(leadPulses, 18), 30, ePhrygian,
  (index) => Number(octaveHits.has(index)))
const hatRests = goldenSelection(indices(cycles * hatSteps), 640)
const hatNotes = grid(cycles, hatSteps, (index) =>
  hatRests.has(index) ? '~' : ['hh', 'ho'][bitParity(index + 19)])
const counterGate = cycleMask(cycles, (cycle) => !rudinShapiro(Math.floor(cycle / 3) + 6))

const pad = note("<[e3,b3,g4] [f3,c4,a4] [c3,g3,e4] [d3,a3,f4]>/2").s("triangle").gain(0.0944)
const lead = note(leadNotes).s("sine").gain(0.1413)
const wideCounter = note("<[~ ~ e3 ~ g3 ~ f3 ~] [b2 ~ ~ d3 ~ e3 ~ ~] [c3 ~ e3 g3 ~ ~ a3 ~ f3] [e3 ~ ~ ~ f3 ~ d3 ~] [g3 ~ e3 ~ ~ b2 c3 ~]>").s("sawtooth").mask(counterGate).gain(0.1259)
const counter = note("<[e3 ~ f3 g3 ~ e3 b2 ~ ~] [e3 ~ c3 e3 ~ f3 ~ ~ d3] [e3 ~ g3 ~ f3 e3 ~ b2 ~]>").s("sawtooth").mask(counterGate).gain(0.1259)
const introBass = note("<[e1 ~ ~ ~] [e1 ~ ~ ~] [f1 ~ ~ ~] [e1 ~ ~ ~]>").s("sine").gain(0.3146)
const introKick = s("<[[bd ~ ~] [~ ~ ~] [~ bd ~]] [[bd ~ ~] [~ ~ bd] [~ ~ ~]]>").gain(0.4691)
const hats = s(hatNotes).gain(0.0794)
const kickFill = s("[[bd ~ ~] [~ ~ bd] [~ ~ ~]]").gain(0.4691)
const bass = note("<[e1 ~ e2 ~] [e1 ~ f1 ~] [c2 ~ b1 ~] [e1 ~ g1 e1] [d2 ~ ~ b1]>").s("sine").gain(0.3146)
const kick = s("<[[bd ~ ~] [bd ~ ~] [bd ~ ~]] [[bd ~ ~] [~ bd ~] [bd ~ ~]] [[bd ~ bd] [~ ~ ~] [bd ~ ~]]>").gain(0.4691)
const snare = s("<[[~ ~ rs] [sd ~ ~] [~ ~ sd]] [[~ ~ ~] [sd ~ rs] [~ sd ~]] [[~ ~ rs] [~ sd ~] [~ ~ sd]]>").gain(0.2512)
const snareFill = s("[[~ ~ rs] [sd ~ rs] [sd sd sd]]").gain(0.2512)
const peakBass = note("<[e1 ~ e1 g1] [f1 ~ c2 ~] [d2 ~ a1 ~] [e1 ~ ~ b1] [c2 ~ b1 a1] [f1 ~ e1 ~] [g1 ~ d2 ~]>").s("sine").gain(0.3146)
const peakKick = s("<[[bd ~ ~] [~ ~ bd] [bd ~ ~]] [[bd ~ bd] [~ ~ ~] [~ bd ~]] [[bd ~ ~] [bd ~ ~] [~ ~ bd]] [[bd ~ ~] [~ bd ~] [bd ~ bd]]>").gain(0.4691)
const peakSnare = s("<[[~ ~ ~] [sd ~ ~] [~ ~ rs]] [[~ rs ~] [sd ~ ~] [~ sd ~]] [[~ ~ ~] [~ sd ~] [rs ~ ~]] [[~ ~ rs] [sd ~ ~] [~ ~ sd]] [[~ ~ ~] [sd ~ rs] [~ ~ ~]]>").gain(0.2512)
const breakPad = note("<[a2,e3,c4] [f2,c3,a3] [d3,a3,f4] [e3,b3,d4]>/3").s("triangle").gain(0.0944)
const returnBass = note("<[c2 ~ c2 ~] [d2 ~ d2 ~] [e1 ~ e2 ~] [e1 ~ b1 d2]>").s("sine").gain(0.3146)
const singleKick = s("[[bd ~ ~] [~ ~ ~] [~ ~ ~]]").gain(0.4691)
const returnSnare = s("<[[~ ~ ~] [rs ~ ~] [~ ~ ~]] [[~ ~ ~] [sd ~ ~] [~ ~ rs]]>").gain(0.2512)
const closingPad = note("[e3,b3,g4]").s("triangle").gain(0.0944)
const closingBass = note("[e1 ~ ~ ~]").s("sine").gain(0.3146)

arrange(
  [8, stack(pad, lead, wideCounter)],
  [11, stack(pad, lead, counter, introBass, introKick, hats).early(8)],
  [1, stack(pad, lead, counter, introBass, kickFill, hats).early(19)],
  [15, stack(lead, counter, bass, kick, snare, hats).early(20)],
  [1, stack(lead, counter, bass, kickFill, snareFill, hats).early(35)],
  [15, stack(pad, lead, wideCounter, peakBass, peakKick, peakSnare, hats).early(36)],
  [1, stack(pad, lead, wideCounter, peakBass, peakKick, snareFill, hats).early(51)],
  [12, stack(breakPad, lead, counter, hats).early(52)],
  [7, stack(breakPad, lead, counter, returnBass, singleKick, returnSnare, hats).early(64)],
  [1, stack(breakPad, lead, counter, returnBass, kickFill, snareFill, hats).early(71)],
  [15, stack(pad, lead, counter, peakBass, peakKick, snare, hats).early(72)],
  [1, stack(pad, lead, counter, peakBass, peakKick, snareFill, hats).early(87)],
  [11, stack(pad, lead, wideCounter, returnBass, peakKick, peakSnare, hats).early(88)],
  [1, stack(pad, lead, wideCounter, returnBass, kickFill, snareFill, hats).early(99)],
  [10, stack(pad, lead, counter, introBass, hats).early(100)],
  [4, stack(closingPad, lead, closingBass).early(110)],
)
