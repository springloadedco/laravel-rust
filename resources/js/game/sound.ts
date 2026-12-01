// The game's sounds, each a short synthesized tone.

import { store, stored } from './storage'

type Sound = 'pinch' | 'pinched' | 'dash' | 'round' | 'end'

export type Note = [from: number, to: number, seconds: number, wave: OscillatorType]

const NOTES: Record<Sound, Note[]> = {
    pinch: [[520, 940, 0.09, 'square']],
    pinched: [[330, 80, 0.4, 'sawtooth']],
    dash: [[760, 240, 0.13, 'triangle']],
    round: [[440, 440, 0.12, 'square'], [660, 660, 0.2, 'square']],
    end: [[660, 660, 0.12, 'triangle'], [520, 520, 0.12, 'triangle'], [390, 390, 0.25, 'triangle']],
}

let audio: AudioContext | null = null
let isMuted = stored('crab-tag-muted') === '1'

/** Browsers only let a page make sound after a tap or a key press, so call this from one. */
export function unlockSound() {
    audio ??= new AudioContext()
    void audio.resume()
}

export function isSoundMuted() {
    return isMuted
}

export function setSoundMuted(muted: boolean) {
    isMuted = muted
    store('crab-tag-muted', muted ? '1' : '0')
}

export function playSound(sound: Sound) {
    playNotes(NOTES[sound])
}

/** Plays notes one after another, each as [frequency at the start, frequency at the end, seconds, wave]. */
export function playNotes(notes: Note[], volume = 0.06) {
    if (!audio || isMuted || audio.state !== 'running') return

    let at = audio.currentTime
    for (const [from, to, seconds, wave] of notes) {
        const oscillator = audio.createOscillator()
        const gain = audio.createGain()
        oscillator.type = wave
        oscillator.frequency.setValueAtTime(from, at)
        oscillator.frequency.exponentialRampToValueAtTime(to, at + seconds)
        gain.gain.setValueAtTime(volume, at)
        gain.gain.exponentialRampToValueAtTime(0.001, at + seconds)
        oscillator.connect(gain).connect(audio.destination)
        oscillator.start(at)
        oscillator.stop(at + seconds)
        at += seconds
    }
}
