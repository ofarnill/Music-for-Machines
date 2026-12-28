setcps(0.4222222222222222)

const grid = (cycles, steps, token) =>
  mini('<' + Array.from({ length: cycles }, (_, cycle) => {
    const bar = Array.from({ length: steps }, (_, step) => token(cycle * steps + step, step))
    return '[' + bar.join(' ') + ']'
  }).join(' ') + '>')

const cycleMask = (cycles, enabled) =>
  mini('<' + Array.from({ length: cycles }, (_, cycle) => Number(enabled(cycle))).join(' ') + '>')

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

const fibonacciWord = (length) => {
  let word = '0'
  while (word.length < length) word = word.replace(/[01]/g, (bit) => bit === '0' ? '01' : '0')
  return word
}

const cycles = 92
const hatSteps = 9
const hatStart = 21
const word = fibonacciWord(cycles * hatSteps + hatStart)
const leadNotes = grid(cycles, 6, (index) => word[index + 13] === '0' ? 'e4' : 'a4')
const leadPlays = (cycle) => word[Math.floor(cycle / 2) + 4] === '0'
const leadGate = cycleMask(cycles, leadPlays)
const counterGate = cycleMask(cycles, (cycle) => !leadPlays(cycle))

const hatHits = Array.from({ length: cycles * hatSteps }, (_, index) => index)
  .filter((index) => word[index + hatStart] === '0')
const hatRests = goldenSelection(hatHits, 49)
const hatNotes = grid(cycles, hatSteps, (index) =>
  word[index + hatStart] === '0' && !hatRests.has(index) ? 'hh' : '~')

const lead = note(leadNotes).s("sine").mask(leadGate).gain(0.2985)
const introPad = note("<[a2,e3,b3,c4] [f2,c3,a3,e4] [d3,a3,e4,f4] [g2,d3,a3,b3] [c3,g3,b3,d4]>/3").s("triangle").gain(0.1413)
const introBass = note("<a1 ~ [a1 ~ e2] ~ [f1 ~] ~>").s("sine").gain(0.3162)
const bass = note("<[a1 ~ ~] [a1 ~ e2] f1 [~ d2 ~] [g1 ~ ~] [a1 ~ c2]>").s("sine").gain(0.3162)
const kick = s("<[[bd ~ ~] [~ ~ ~]] [[bd ~ ~] [~ bd ~]] [[bd ~ ~] [~ ~ bd]]>").swingBy(0.023644444444444444, 4).gain(0.4732)
const snare = s("<[[~ ~ ~] [sd ~ ~]] [[~ rs ~] [sd ~ ~]] [[~ ~ ~] [~ sd ~]]>").swingBy(0.030400000000000003, 4).gain(0.2985)
const hats = s(hatNotes).swingBy(0.04053333333333333, 4).gain(0.1585)
const widePad = note("<[a2,e3,g3,b3,c4] [d3,a3,c4,e4,f4] [f2,c3,e3,g3,a3] [e3,b3,d4,f4]>/2").s("triangle").gain(0.1413)
const wideBass = note("<[a1 ~ e2] [d2 ~ a1] [f1 ~ c2] [e1 b1 ~]>").s("sine").gain(0.3162)
const loops = s("{hh ~ ~}%12,{hh ~ ~ ~ ~}%12,{rs ~ ~ ~ ~ ~ ~}%12").gain(0.0708)
const counterline = note("<[~ c3 ~] [~ e3 a3] [~ f3 ~] [~ d3 b3] [~ g3 e3]>").s("sine").mask(counterGate).gain(0.1413)
const kickFill = s("<[bd ~ ~ ~ bd ~] [~ bd ~ ~ ~ ~]>").swingBy(0.023644444444444444, 4).gain(0.4732)
const snareFill = s("<[~ rs ~ sd ~ ht] [~ ~ sd ~ ~ ~]>").swingBy(0.030400000000000003, 4).gain(0.2985)
const percussionFill = s("[hh ~ [hh rs] ~ hh ~]").gain(0.0708)
const chromaticPad = note("<[e2,b2,g#3,d4,e5] [a2,e3,g3,c4,e5] [g#2,e3,b3,d4,e5] [g2,d3,f3,b3,e5] [f#2,c3,a3,d4,e5] [f2,c3,a3,d4,e5]>/2").s("triangle").gain(0.1413)
const chromaticBass = note("<e1 a1 g#1 g1 f#1 f1>/2").s("sine").gain(0.3162)
const returnBass = note("<[g1 ~ d2] [a1 ~ e2] [e1 ~ b1] [f1 ~ c2]>").s("sine").gain(0.3162)
const returnKick = s("<[bd ~ ~ bd ~ ~] [bd ~ ~ ~ bd ~] ~ ~ ~ [bd ~ ~ ~ ~ ~] [bd ~ ~ ~ ~ bd] [~ ~ bd ~ ~ ~]>").swingBy(0.023644444444444444, 4).gain(0.4732)
const returnSnare = s("<[~ rs ~ sd ~ ~] [~ ~ rs ~ sd ~] ~ ~ ~ ~ [~ ~ rs ~ ~ ~] [~ ~ ~ sd ~ ~]>").swingBy(0.030400000000000003, 4).gain(0.2985)
const returnHats = s("<[hh ~ hh ~ hh hh] [hh ~ hh ho ~ hh] [~ ~ hh ~ ~ ~] [~ hh ~ ~ ~ ~] [~ hh ~ ~ hh ~] [hh ~ hh ~ hh ~] [hh ~ hh ~ hh hh] [hh ~ hh ho ~ hh]>").swingBy(0.04053333333333333, 4).gain(0.1585)
const returnLoop = s("{~ hh ~ ~ ~}%12").gain(0.0708)
const highLead = note("<[e5 ~ g5 a5 ~ c6] [b5 ~ a5 e5 ~ g5] [c6 a5 ~ f5 a5 ~] [g5 ~ e5 g5 b5 ~] [d6 ~ b5 g5 ~ e5] [a5 ~ c6 e6 ~ b5]>").s("sine").mask(leadGate).gain(0.2985)
const peakPad = note("<[a2,e3,g3,b3,c4] [g2,d3,a3,b3,e4] [f2,c3,e3,g3,a3] [e2,b2,d3,g#3,f4]>/2").s("triangle").gain(0.1413)
const peakBass = note("<[a1 ~ e2 g1 ~ c2] [g1 d2 ~ b1 d2 ~] [f1 ~ c2 e2 a1 ~] [e1 b1 ~ d2 ~ g#1]>").s("sine").gain(0.3162)
const peakKick = s("<[~ bd ~ ~ bd ~] [bd ~ ~ bd ~ bd] [~ ~ bd bd ~ ~] [bd ~ bd ~ ~ bd]>").swingBy(0.023644444444444444, 4).gain(0.4732)
const peakSnare = s("<[~ ~ rs ~ sd ~] [~ sd ~ ~ ~ rs] [~ ~ sd ~ rs ~] [~ rs ~ sd ~ sd]>").swingBy(0.030400000000000003, 4).gain(0.2985)
const peakCounter = note("<[~ a3 e3] [~ g3 d3] [~ f3 c4] [~ b3 e3]>").s("sine").mask(counterGate).gain(0.1413)
const kickBreak = s("<[bd ~ ~ bd ~ ~] [bd ~ ~ ~ ~ ~]>").swingBy(0.023644444444444444, 4).gain(0.4732)
const snareBreak = s("<[~ rs ~ [sd ht] ~ sd] [~ ~ ~ sd ~ ~]>").swingBy(0.030400000000000003, 4).gain(0.2985)
const hatsBreak = s("<[hh ~ hh ho ~ hh] [~ hh ~ ~ ~ ~]>").swingBy(0.04053333333333333, 4).gain(0.1585)
const outroLead = note("<[e5 ~ ~ c5 ~ ~] [b4 ~ g4 ~ ~ ~] [a4 ~ ~ ~ ~ ~]>").s("sine").mask(leadGate).gain(0.2985)
const outroPad = note("<[g2,d3,f3,a3,b3] [f2,c3,e3,g3,a3] [e2,b2,d3,f3,g#3]>/2").s("triangle").gain(0.1413)
const outroBass = note("<g1 f1 ~ e1 ~>").s("sine").gain(0.3162)
const outroHats = s("{hh ~ ~ ~ ~ ~ ~}%12").swingBy(0.04053333333333333, 4).gain(0.1585)
const outroLoop = s("{hh ~ ~ ~ ~ ~ ~}%12").gain(0.0708)
const outroCounter = note("{~ e3 ~ ~ ~ a3 ~ ~ ~}%12").s("sine").mask(counterGate).gain(0.1413)
const closingPad = note("<~ ~ [d3,a3,c4,e4,f4] [f3,c4,e4,g4,a4] [e3,b3,d4,f4,g#4] [a2,e3,g3,b3,c4]>").s("triangle").gain(0.1413)
const closingBass = note("<~ ~ d2 f1 e1 a1>").s("sine").gain(0.3162)

stack(
  arrange(
    [10, stack(lead, introPad, introBass)],
    [14, stack(lead, introPad, bass, kick, snare, hats).early(10)],
    [12, stack(lead, widePad, wideBass, kick, snare, hats, loops, counterline).early(24)],
    [2, stack(lead, widePad, wideBass, kickFill, snareFill, hats, percussionFill, counterline).early(36)],
    [12, stack(chromaticPad, chromaticBass).early(38)],
    [8, stack(lead, introPad, returnBass, returnKick, returnSnare, returnHats, returnLoop).early(50)],
    [16, stack(highLead, peakPad, peakBass, peakKick, peakSnare, hats, loops, peakCounter).early(58)],
    [2, stack(highLead, peakPad, peakBass, kickBreak, snareBreak, hatsBreak, loops, peakCounter).early(74)],
    [10, stack(outroLead, outroPad, outroBass, outroHats, outroLoop, outroCounter).early(76)],
    [6, stack(closingPad, closingBass).early(86)],
  ),
  note("e5").s("triangle").slow(92).late(38).clip(0.065217391).gain(0.0452),
  note("e5").s("triangle").slow(92).late(44).clip(0.061594203).gain(0.0381),
  note("e5").s("sine").slow(92).late(77.5).clip(0.002173913).gain(0.1940),
  note("b3").s("sine").slow(92).late(82.16666666666667).clip(0.002536232).gain(0.0819),
  note("b4").s("sine").slow(92).late(89).clip(0.009057971).gain(0.1523),
  note("a4").s("sine").slow(92).late(89.33333333333333).clip(0.009057971).gain(0.1343)
)
