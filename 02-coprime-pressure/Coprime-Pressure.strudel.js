setcps(0.7473445256551107)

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

const isPrime = (n) => {
  if (n < 2) return false
  for (let divisor = 2; divisor * divisor <= n; divisor++) {
    if (n % divisor === 0) return false
  }
  return true
}

const pitchSet = ['bb3', 'c#4', 'f4', 'ab4', 'c5']
const leadNotes = melody(48, euclidean(3, 16), 0, pitchSet)
const primeGate = cycleMask(154, (cycle) => !isPrime(cycle + 4))
const percussionCycle = (sample, steps) => '{' + sample + ' ~'.repeat(steps - 1) + '}%20'
const coprimeLoops = [['rs', 5], ['lt', 7], ['ht', 11]]
  .map(([sample, steps]) => percussionCycle(sample, steps)).join(',')

const percussion = s(mini(coprimeLoops)).mask(primeGate).gain(0.1960)
const bass = note("<[bb1 ~ bb1 f2] [~ bb1 ~ ab1] [gb1 ~ db2 ~] [bb1 f2 ~ bb1] [ab1 ~ bb1 ~]>").s("sine").gain(0.2923)
const kick = s("<[bd ~ ~ bd ~ ~ bd ~] [bd ~ bd ~ ~ bd ~ ~] [bd ~ ~ ~ bd ~ ~ bd] [bd ~ ~ bd ~ bd ~ ~]>").gain(0.6196)
const hats = s("<[hh ~ ho hh ~ hh hh ~] [hh ~ hh [hh hh] ~ ho hh hh] [hh hh ~ hh ho ~ hh ~] [~ hh hh ho hh ~ hh hh]>").gain(0.2199)
const lead = note(leadNotes).s("sine").gain(0.2239)
const snare = s("<[~ ~ sd ~ ~ sd ~ ~] [~ ~ sd ~ [sd ~] ~ ~ sd] [~ ~ ~ sd ~ ~ sd ~] [~ ~ sd ~ ~ ~ sd ~]>").gain(0.3485)

arrange(
  [12, stack(percussion, bass, kick, hats)],
  [24, stack(lead, percussion, bass, kick, snare, hats).early(12)],
  [12, stack(lead, percussion, hats, snare).early(36)],
  [24, stack(lead, percussion, bass, kick, snare, hats).early(48)],
  [16, stack(percussion, bass, hats).early(72)],
  [16, stack(lead, percussion, kick, hats, snare).early(88)],
  [32, stack(lead, percussion, bass, kick, snare, hats).early(104)],
  [18, stack(lead, percussion, bass, hats).early(136)],
)
