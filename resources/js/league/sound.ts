import { Note, playNotes } from '../game/sound'

export type LeagueSound = 'kick' | 'touch' | 'bounce' | 'pad' | 'whistle' | 'goal' | 'conceded' | 'win' | 'over'

const NOTES: Record<LeagueSound, Note[]> = {
    kick: [[220, 70, 0.11, 'square']],
    touch: [[170, 80, 0.07, 'triangle']],
    bounce: [[130, 60, 0.06, 'triangle']],
    pad: [[520, 1040, 0.12, 'sine']],
    whistle: [[1480, 1560, 0.22, 'sine']],
    goal: [[392, 392, 0.1, 'square'], [523, 523, 0.1, 'square'], [659, 659, 0.1, 'square'], [784, 784, 0.3, 'square']],
    conceded: [[330, 110, 0.5, 'sawtooth']],
    win: [[523, 523, 0.12, 'square'], [659, 659, 0.12, 'square'], [784, 784, 0.12, 'square'], [1047, 1047, 0.4, 'square']],
    over: [[660, 660, 0.14, 'triangle'], [520, 520, 0.14, 'triangle'], [390, 390, 0.3, 'triangle']],
}

export function playLeagueSound(sound: LeagueSound) {
    playNotes(NOTES[sound], sound === 'touch' || sound === 'bounce' ? 0.035 : 0.06)
}
