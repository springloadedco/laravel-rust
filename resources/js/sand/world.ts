import { Sim, Stroke } from './sim'

/**
 * What the server sends on every beat. Once a second it adds the hash of its world before the
 * strokes, and how the vote stands. A beat on which people voted gravity over says so.
 */
type Beat = {
    tick: number
    strokes: Stroke[]
    turn?: boolean
    hash?: number
    here?: number
    stepMicros?: number
    votes?: number
    votesNeeded?: number
}
type Snapshot = { tick: number; cells: string }

export type Hud = {
    status: 'loading' | 'live' | 'reconnecting'
    here: number
    /** How many times this world matched the server's, and how many times it had to be loaded again. */
    checks: number
    reloads: number
    secondsToFlip: number
    /** How often gravity turns over, in seconds. */
    flipSeconds: number
    isUpsideDown: boolean
    /** How many people here vote to turn gravity over now, how many votes turn it, and whether this page is one. */
    votes: number
    votesNeeded: number
    hasVoted: boolean
    serverStepMicros: number
    stepMicros: number
}

/** A page this many ticks behind steps faster until it has caught up. */
const LATE = 6
const MAX_STEPS_PER_FRAME = 12
/** A page this many ticks behind asks for the whole world again instead. */
const TOO_LATE = 600

/**
 * This page's copy of the world everyone shares. The server sends the whole world once, and then
 * only strokes and the ticks they were painted on. The page steps its copy with the same rules,
 * never past a tick it might still hear about.
 */
export class SharedWorld {
    hasWorld = false

    private stream: EventSource | null = null
    private status: Hud['status'] = 'loading'
    private beats: Beat[] = []
    /** The latest beat the server has sent, and the latest one painted here. */
    private latest = 0
    private applied = -1
    /** Steps the clock says are due, as a fraction. */
    private owed = 0
    private here = 0
    private checks = 0
    private reloads = 0
    /** The token the server gave this page's stream, which it votes with. */
    private seat: string | null = null
    private votes = 0
    private votesNeeded = 1
    private hasVoted = false
    private gravity = 1
    private serverStepMicros = 0
    private stepMicros = 0

    constructor(private sim: Sim) {}

    connect() {
        this.disconnect()

        const stream = new EventSource('/sand/events')
        stream.addEventListener('seat', (event) => {
            this.seat = event.data
            this.hasVoted = false
        })
        stream.addEventListener('world', (event) => this.load(JSON.parse(event.data)))
        stream.addEventListener('beat', (event) => this.hear(JSON.parse(event.data)))
        // The browser opens the stream again by itself, and the server starts it with the world...
        stream.addEventListener('error', () => this.wait('reconnecting'))
        this.stream = stream
    }

    disconnect() {
        this.stream?.close()
        this.stream = null
        this.wait(this.hasWorld ? 'reconnecting' : 'loading')
    }

    /** Step the world as far as the clock allows and the server has told. */
    advance(seconds: number) {
        if (this.status !== 'live') return

        const { sim } = this
        const behind = this.latest + sim.ticksPerBeat - sim.tick
        if (behind > TOO_LATE) return this.reload()

        this.owed = Math.min(this.owed + seconds * sim.ticksPerSecond, MAX_STEPS_PER_FRAME)
        let steps = Math.floor(this.owed)
        this.owed -= steps
        if (behind > LATE) steps = Math.min(MAX_STEPS_PER_FRAME, steps + Math.ceil((behind - LATE) / 4))

        const began = performance.now()
        let stepped = 0

        for (;;) {
            const beat = this.beats[0]
            if (beat && beat.tick < sim.tick) return this.reload()
            if (beat?.tick === sim.tick) {
                this.beats.shift()
                if (!this.paint(beat)) return this.reload()
                continue
            }

            // Strokes may land on this tick, and the server hasn't said yet...
            const isWaiting = sim.tick % sim.ticksPerBeat === 0 && this.applied !== sim.tick
            if (steps === 0 || isWaiting) break

            sim.step()
            steps--
            stepped++
        }

        if (stepped > 0) this.stepMicros += ((performance.now() - began) * 1000 / stepped - this.stepMicros) * 0.05
    }

    /** Vote to turn gravity over, or take the vote back. The server turns it once enough people agree. */
    async vote(turn: boolean) {
        if (!this.seat) return

        this.hasVoted = turn
        const response = await fetch('/api/sand/votes', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
            body: JSON.stringify({ token: this.seat, turn }),
        }).catch(() => null)
        if (!response?.ok) {
            this.hasVoted = !turn
            return
        }

        const tally = await response.json()
        this.votes = tally.votes
        this.votesNeeded = tally.votesNeeded
        if (tally.turning) this.hasVoted = false
    }

    hud(): Hud {
        const { sim } = this
        // Votes are to turn gravity from the way it was, so they end when it turns...
        if (this.hasWorld && sim.gravity !== this.gravity) {
            this.gravity = sim.gravity
            this.votes = 0
            this.hasVoted = false
        }

        return {
            status: this.status,
            here: this.here,
            checks: this.checks,
            reloads: this.reloads,
            secondsToFlip: (this.hasWorld ? sim.ticksToTurn : sim.flipTicks) / sim.ticksPerSecond,
            flipSeconds: sim.flipTicks / sim.ticksPerSecond,
            isUpsideDown: this.hasWorld && sim.gravity < 0,
            votes: this.votes,
            votesNeeded: this.votesNeeded,
            hasVoted: this.hasVoted,
            serverStepMicros: this.serverStepMicros,
            stepMicros: Math.round(this.stepMicros),
        }
    }

    private load(snapshot: Snapshot) {
        const cells = Uint8Array.from(atob(snapshot.cells), (character) => character.charCodeAt(0))
        // A world this page's rules can't read comes from newer rules, which a fresh page loads...
        if (!this.sim.loadWorld(snapshot.tick, cells)) return window.location.reload()

        this.beats = []
        this.latest = snapshot.tick
        this.applied = -1
        this.owed = 0
        this.hasWorld = true
        this.status = 'live'
    }

    private hear(beat: Beat) {
        this.beats.push(beat)
        this.latest = beat.tick
    }

    /** Paint a beat's strokes. False if this world wasn't the server's when it got here. */
    private paint(beat: Beat) {
        if (beat.hash !== undefined) {
            if (this.sim.hash() !== beat.hash) return false

            this.checks++
            this.here = beat.here ?? this.here
            this.serverStepMicros = beat.stepMicros ?? this.serverStepMicros
            this.votes = beat.votes ?? this.votes
            this.votesNeeded = beat.votesNeeded ?? this.votesNeeded
        }

        if (beat.turn) this.sim.turn()
        for (const stroke of beat.strokes) this.sim.paint(stroke)
        this.applied = beat.tick

        return true
    }

    /** Stop stepping until the server sends the world. */
    private wait(status: Hud['status']) {
        this.status = status
        this.beats = []
    }

    /** Ask for the whole world again. */
    private reload() {
        this.reloads++
        this.connect()
    }
}
