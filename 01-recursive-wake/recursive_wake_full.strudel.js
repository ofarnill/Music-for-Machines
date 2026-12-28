setcps(0.44761904761904764)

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

const cycleMask = (cycles, enabled) =>
  mini('<' + Array.from({ length: cycles }, (_, cycle) => Number(enabled(cycle))).join(' ') + '>')

const bitParity = (n) => {
  let parity = 0
  for (; n; n &= n - 1) parity ^= 1
  return parity
}

const cycles = 99
const dDorian = ['d4', 'e4', 'f4', 'g4', 'a4', 'b4', 'c5']
const leadNotes = melody(cycles, euclidean(6, 14), 26, dDorian)
const padGate = cycleMask(cycles, (cycle) => bitParity(Math.floor(cycle / 5) + 1))

const introLead = note("<[~ d4 ~ a4] [~ ~ e4 ~] [f4 ~ e4 ~] [~ a4 ~ ~]>").s("sine").gain(0.2512)
const introPad = note("<[d3,a3,e4] [f3,c4,g4] [g3,d4,b4]>/3").s("triangle").mask(padGate).gain(0.1413)
const lead = note(leadNotes).s("sine").gain(0.2512)
const pad = note("<[d3,a3,e4] [g2,d3,f3,b3] [f3,c4,g4] [e3,b3,d4,g4] [a2,e3,g3,c4]>/3").s("triangle").mask(padGate).gain(0.1413)
const bassIntro = note("<[d2 ~] ~ [a1 ~] ~ [g1 ~] [d2 ~] ~ [c2 ~]>").s("sine").gain(0.2661)
const kickIntro = s("<[bd ~ ~ ~ ~ ~ ~] [bd ~ ~ ~ ~ bd ~] [bd ~ ~ bd ~ ~ ~]>").gain(0.4072)
const hatsIntro = s("<[~ hh ~ ~ hh ~ ~] [~ ~ hh ~ ~ hh ~] [hh ~ ~ hh ~ ~ ho]>").gain(0.1445)
const highPad = note("<[d4,a4,e5] [g3,b3,d4,a4] [f3,a3,c4,g4] [e3,b3,d4,g4] [a3,c4,e4,b4]>/3").s("triangle").mask(padGate).gain(0.1413)
const bass = note("<d2 d2 [~ a1] g1 f1 [d2 ~] c2 a1>").s("sine").gain(0.2661)
const kick = s("<[bd ~ ~ bd ~ ~ ~] [bd ~ ~ ~ ~ bd ~] [bd ~ bd ~ ~ ~ ~]>").gain(0.4072)
const hats = s("<[hh ~ hh hh ~ hh ho] [hh hh ~ hh ~ hh ~] [~ hh hh ~ ho hh hh]>").gain(0.1445)
const snare = s("<[~ ~ ~ sd ~ ~ ~] [~ ~ ~ sd ~ ~ rs] [~ ~ ~ ~ sd ~ ~]>").gain(0.2290)
const kickFill = s("<[bd ~ ~ ~ ~ ~ ~] [bd ~ ~ ~ ~ ~ ~]>").gain(0.4072)
const snareFill = s("<[~ ~ ~ sd ~ ~ rs] [~ ~ ~ ~ rs [sd sd] ~]>").gain(0.2290)
const breakPad = note("<[d3,a3,e4] [e3,b3,f4] [g3,d4,a4] [f3,c4,e4]>/2").s("triangle").mask(padGate).gain(0.1413)
const breakHats = s("<[~ ~ ~ ~ hh ~ ~] ~ [~ ~ hh ~ ~ ho ~] ~>").gain(0.1445)
const bassMiddle = note("<[d2 ~] [~ a1] [g1 ~] [d2 ~] [f1 ~] [~ c2] ~ [a1 ~]>").s("sine").gain(0.2661)
const kickMiddle = s("<[bd ~ ~ ~ bd ~ ~] [bd ~ ~ ~ ~ ~ bd] [~ bd ~ ~ bd ~ ~]>").gain(0.4072)
const snareMiddle = s("<[~ ~ ~ sd ~ ~ rs] [~ ~ rs ~ ~ sd ~]>").gain(0.2290)
const hatsMiddle = s("<[hh ~ hh ho hh] [~ hh hh ~ ho] [hh ~ ho hh ~]>").gain(0.1445)
const widePad = note("<[d3,a3,f4,e5] [g3,d4,f4,b4] [f3,c4,g4,a4] [e3,b3,d4,g4] [a3,e4,g4,c5]>/2").s("triangle").mask(padGate).gain(0.1413)
const bassPeak = note("<[d2 ~] [d2 a1] [~ a1] [g1 ~] [f1 ~] [d2 ~] [c2 ~] [a1 ~]>").s("sine").gain(0.2661)
const snarePeak = s("<[~ ~ ~ sd ~ ~ rs] [~ ~ rs ~ sd ~ ~] [~ ~ ~ [sd rs] ~ ~ ~]>").gain(0.2290)
const hatsPeakFill = s("<[hh ~ hh ~ hh ho hh] [hh hh ~ [hh hh] ho ~ ~]>").gain(0.1445)
const snarePeakFill = s("<[~ ~ ~ sd ~ rs ~] [~ ~ sd ~ [rs sd] ~ ~]>").gain(0.2290)
const kickOutro = s("<[bd ~ ~ ~ ~ ~ ~] ~ [~ ~ ~ bd ~ ~ ~] ~>").gain(0.4072)
const hatsOutro = s("<[hh ~ ~ hh ~ ~ ~] [~ ~ hh ~ ~ ~ ho] [~ hh ~ ~ ~ ~ ~] ~>").gain(0.1445)
const kickRest = s("~").gain(0.4072)
const hatsTail = s("<~ [~ ~ ~ ~ hh ~ ~]>").gain(0.1445)
const outroLead = note("<[d4 ~ a4 ~] [~ f4 ~ e4] [~ ~ d4 ~] [~ ~ ~ ~] [a4 ~ ~ ~]>").s("sine").gain(0.2512)
const outroPad = note("<[f3,a3,d4] [g3,d4,e4] [d3,a3,e4]>/4").s("triangle").mask(padGate).gain(0.1413)

stack(
  arrange(
    [10, stack(introLead, introPad)],
    [12, stack(lead, pad, bassIntro, kickIntro, hatsIntro).early(10)],
    [13, stack(lead, highPad, bass, kick, hats, snare).early(22)],
    [2, stack(lead, highPad, bass, kickFill, hats, snareFill).early(35)],
    [11, stack(lead, breakPad, breakHats).early(37)],
    [13, stack(lead, pad, bassMiddle, kickMiddle, snareMiddle, hatsMiddle).early(48)],
    [14, stack(lead, widePad, bassPeak, kick, hats, snarePeak).early(61)],
    [2, stack(lead, widePad, bassPeak, kick, hatsPeakFill, snarePeakFill).early(75)],
    [8, stack(lead, pad, kickOutro, hatsOutro).early(77)],
    [4, stack(lead, pad, kickRest, hatsTail).early(85)],
    [10, stack(outroLead, outroPad).early(89)],
  ),
  note("a4").s("sine").slow(99).late(9.714285714285714).clip(0.000721501).gain(0.1005),
  note("d5").s("sine").slow(99).late(21.714285714285715).clip(0.000721501).gain(0.1306),
  note("a5").s("sine").slow(99).late(36.57142857142857).clip(0.000721501).gain(0.1432),
  note("c5").s("sine").slow(99).late(47.714285714285715).clip(0.000721501).gain(0.1206),
  note("e5").s("sine").slow(99).late(61.42857142857143).clip(0.000721501).gain(0.1758),
  note("b5").s("sine").slow(99).late(68.71428571428571).clip(0.000721501).gain(0.1532),
  note("d5").s("sine").slow(99).late(76.57142857142857).clip(0.000721501).gain(0.1633),
  note("f4").s("sine").slow(99).late(88.71428571428571).clip(0.000721501).gain(0.1080),
  note("d4").s("sine").slow(99).late(98).clip(0.006493506).gain(0.1331)
)
