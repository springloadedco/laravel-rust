import { Sim } from './sim'

/**
 * What the server sends on every beat: the edits that landed on it, six bytes each in base64.
 * Once a second it adds the hash of its world before the edits, and how it's doing.
 */
type Beat = {
    tick: number
    edits?: string
    hash?: number
    here?: number
    stepMicros?: number
    awake?: number
    loose?: number
    total?: number
}
type Snapshot = { tick: number; cells: string }

export type Hud = {
    status: 'loading' | 'live' | 'reconnecting'
    here: number
    /** How many times this world matched the server's, and how many times it had to be loaded again. */
    checks: number
    reloads: number
    serverStepMicros: number
    stepMicros: number
    /** How many chunks the server visited on its last step, of how many. */
    awake: number
    chunks: number
    loose: number
    edits: number
}

/** A page this many ticks behind steps faster until it has caught up. */
const LATE = 6
const MAX_STEPS_PER_FRAME = 12
/** A page this many ticks behind asks for the whole world again instead. */
const TOO_LATE = 300

const bytes = (base64: string) => Uint8Array.from(atob(base64), (character) => character.charCodeAt(0))

/**
 * This page's copy of the world everyone shares. The server sends the whole world once, and then
 * only edits and the ticks they landed on. The page steps its copy with the same rules, never past
 * a tick it might still hear about.
 */
export class SharedWorld {
    hasWorld = false

    private stream: EventSource | null = null
    private status: Hud['status'] = 'loading'
    private beats: Beat[] = []
    private latest = 0
    private applied = -1
    private owed = 0
    private here = 0
    private checks = 0
    private reloads = 0
    private serverStepMicros = 0
    private stepMicros = 0
    private awake = 0
    private loose = 0
    private edits = 0

    constructor(private sim: Sim) {}

    connect() {
        this.disconnect()

        const stream = new EventSource('/cratecraft/events')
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
                if (!this.apply(beat)) return this.reload()
                continue
            }

            // Edits may land on this tick, and the server hasn't said yet...
            const isWaiting = sim.tick % sim.ticksPerBeat === 0 && this.applied !== sim.tick
            if (steps === 0 || isWaiting) break

            sim.step()
            steps--
            stepped++
        }

        if (stepped > 0) this.stepMicros += (((performance.now() - began) * 1000) / stepped - this.stepMicros) * 0.05
    }

    hud(): Hud {
        const { sim } = this

        return {
            status: this.status,
            here: this.here,
            checks: this.checks,
            reloads: this.reloads,
            serverStepMicros: this.serverStepMicros,
            stepMicros: Math.round(this.stepMicros),
            awake: this.awake,
            chunks: (sim.width * sim.height * sim.depth) / sim.chunk ** 3,
            loose: this.loose,
            edits: this.edits,
        }
    }

    private load(snapshot: Snapshot) {
        // A world this page's rules can't read comes from newer rules, which a fresh page loads...
        if (!this.sim.loadWorld(snapshot.tick, bytes(snapshot.cells))) return window.location.reload()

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

    /** Make a beat's edits. False if this world wasn't the server's when it got here. */
    private apply(beat: Beat) {
        if (beat.hash !== undefined) {
            if (this.sim.hash() !== beat.hash) return false

            this.checks++
            this.here = beat.here ?? this.here
            this.serverStepMicros = beat.stepMicros ?? this.serverStepMicros
            this.awake = beat.awake ?? this.awake
            this.loose = beat.loose ?? this.loose
            this.edits = beat.total ?? this.edits
        }

        if (beat.edits) {
            const edits = bytes(beat.edits)
            for (let at = 0; at + 6 <= edits.length; at += 6) {
                this.sim.edit(edits[at], edits[at + 1] | (edits[at + 2] << 8), edits[at + 3], edits[at + 4] | (edits[at + 5] << 8))
            }
        }
        this.applied = beat.tick

        return true
    }

    private wait(status: Hud['status']) {
        this.status = status
        this.beats = []
    }

    private reload() {
        this.reloads++
        this.connect()
    }
}
