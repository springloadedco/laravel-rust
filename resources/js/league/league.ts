import { LeagueSound } from './sound'
import { AT, CAR_SIZE, EVENT, IDLE, Input, PHASE, Pitch, Sim, isSameInput } from './sim'

const TICK = 1000 / 60
/** How many of its own inputs the page remembers, to replay on top of each snapshot. */
const HISTORY = 128
/** The most ticks the page plays ahead of a snapshot. Past this the connection is too slow to predict. */
const MAX_REPLAY = 45
/** With nothing changing, the page still sends its input this often, in ticks, so the server knows how far along it is. */
const KEEPALIVE = 10
/** A correction from the server fades in over about this long, in seconds, instead of jumping. */
const SMOOTHING = 0.09
/** A correction longer than this, in pitch units, is a new place, such as at a kickoff, and jumps. */
const SNAP = 160
const GOAL_SECONDS = 3.2

/** The teams. Their colours are set in league.css for light and dark: `ink` is what reads on `color`. */
export const TEAMS = [
    { name: 'PHP', color: 'var(--c-team-0)', ink: 'var(--c-team-0-ink)' },
    { name: 'Rust', color: 'var(--c-team-1)', ink: 'var(--c-team-1-ink)' },
]

export type Seat = { name: string; isBot: boolean; goals: number; assists: number }

export type Leader = [name: string, goals: number, assists: number, wins: number]

export type Stats = {
    people: number
    bots: number
    watching: number
    matches: number
    goals: [number, number]
    wins: [number, number]
    played: number
    /** Everyone's goals, assists and wins across every match they played, most goals first. */
    leaders: Leader[]
    tickMicros: number
    slowestTickMicros: number
    messagesPerSecond: number
    bytesPerSecond: number
    memory: number
}

type Lineup = [name: string, isBot: boolean, goals: number, assists: number][]

type ServerMessage =
    | { t: 'hello'; room: number; you: number | null; seats: Lineup }
    | { t: 'seat'; seat: number; name: string; bot: boolean }
    | { t: 'goal'; team: number; scorer: number | null; assist: number | null; score: [number, number]; speed: number }
    | { t: 'over'; score: [number, number]; winner: number | null; seats: Lineup }
    | { t: 'match'; seats: Lineup }
    | ({ t: 'stats' } & Stats)
    | { t: 'full' }
    | { t: 'pong'; at: number }

export type Goal = { team: number; scorer: string | null; assist: string | null; isMine: boolean; speed: number; at: number }

export type Result = { score: [number, number]; winner: number | null; seats: Seat[] }

export type Drawn = {
    seat: number
    team: number
    name: string
    isMe: boolean
    x: number
    y: number
    heading: number
    vx: number
    vy: number
    boost: number
    isBoosting: boolean
}

export type Scene = {
    phase: number
    ball: { x: number; y: number; vx: number; vy: number }
    cars: Drawn[]
    /** Whether each boost pad is there to pick up. */
    pads: boolean[]
}

export type Effect = { kind: 'spark' | 'goal'; x: number; y: number; at: number; team: number }

export type ConnectionStatus = 'connecting' | 'open' | 'reconnecting'

export type Hud = {
    status: ConnectionStatus
    /** Whether there is a match to draw yet. */
    isReady: boolean
    isFull: boolean
    isPlaying: boolean
    /** The viewer's seat and team, once playing. */
    me: number | null
    team: number | null
    seats: Seat[]
    score: [number, number]
    /** Seconds of play left. */
    clock: number
    isOvertime: boolean
    phase: number
    /** Seconds left in a kickoff, a celebration, or the wait for the next match. */
    phaseSeconds: number
    boost: number
    goal: Goal | null
    result: Result | null
    stats: Stats | null
    ping: number
}

function seats(lineup: Lineup): Seat[] {
    return lineup.map(([name, isBot, goals, assists]) => ({ name, isBot, goals, assists }))
}

function wrap(angle: number) {
    return angle - Math.round(angle / (2 * Math.PI)) * 2 * Math.PI
}

/**
 * One page's place in the league: its socket, and its own running copy of the match.
 *
 * The server's snapshots are a tenth of a second old by the time they could be drawn. So the page
 * runs the same rules itself, from each snapshot forward through the inputs the server hasn't
 * seen yet, and draws that. The viewer's car answers at once, and the ball it hits moves at once.
 */
export class League {
    pitch: Pitch | null = null
    me: number | null = null
    seats: Seat[] = []
    status: ConnectionStatus = 'connecting'
    isFull = false
    stats: Stats | null = null
    goal: Goal | null = null
    result: Result | null = null
    ping = 60
    effects: Effect[] = []
    /** What the viewer's controls ask for. The controls set it every frame. */
    wanted: Input = IDLE
    /** Called when something the page shows outside the canvas changed. */
    onChange = () => {}
    onSound = (_sound: LeagueSound) => {}

    private sim: Sim | null = null
    private socket: WebSocket | null = null
    private isStopped = false
    private retryIn = 500
    private timers: ReturnType<typeof setTimeout>[] = []
    private pinger: ReturnType<typeof setInterval> | null = null
    private hasPing = false
    private name: string | null = null
    private team: number | null = null

    /** The match now and a tick ago, as the rules' views, and what is still owed to the screen from the last correction. */
    private current = new Float32Array(0)
    private previous = new Float32Array(0)
    private nudge = new Float32Array(0)
    /** How far the frame being drawn is between `previous` and `current`. */
    private alpha = 1
    private debt = 0
    private advancedAt = 0
    private ticks = 0
    private history: Input[] = Array.from({ length: HISTORY }, () => IDLE)
    private sent = { input: IDLE, tick: -KEEPALIVE }

    constructor(private key: string) {}

    async start() {
        this.sim = await Sim.load()
        this.pitch = this.sim.pitch
        if (!this.isStopped) this.connect()
    }

    stop() {
        this.isStopped = true
        this.timers.forEach(clearTimeout)
        if (this.pinger) clearInterval(this.pinger)
        this.socket?.close()
    }

    /** Takes a seat as `name`, on a team or on either, now and again after every reconnect. */
    join(name: string, team: number | null) {
        this.name = name
        this.team = team
        this.send({ t: 'join', name, key: this.key, team })
    }

    /** Gives the seat back to a bot and goes back to watching, without taking it again after a reconnect. */
    leave() {
        this.name = null
        this.team = null
        this.me = null
        this.wanted = IDLE
        this.send({ t: 'leave' })
        this.onChange()
    }

    /** Lets go of the controls at once, for when the page is hidden and its frames stop. */
    letGo() {
        this.wanted = IDLE
        if (this.me !== null) this.sendInput(IDLE)
    }

    /** Runs the match up to `now`, a tick at a time. */
    advance(now: number) {
        const elapsed = Math.min(Math.max(now - this.advancedAt, 0), 250)
        this.advancedAt = now

        const kept = Math.exp(-elapsed / 1000 / SMOOTHING)
        for (let i = 0; i < this.nudge.length; i++) this.nudge[i] *= kept
        while (this.effects.length && now - this.effects[0].at > 1600) this.effects.shift()

        if (!this.sim || !this.current.length) return
        this.debt += elapsed
        for (; this.debt >= TICK; this.debt -= TICK) this.tick(now)
        this.alpha = this.debt / TICK
    }

    /** Everything on the pitch, where the frame being drawn shows it. */
    scene(): Scene | null {
        if (!this.current.length) return null
        const shown = this.shown()

        const cars = this.seats.slice(0, (AT.pads - AT.cars) / CAR_SIZE).map((seat, index): Drawn => {
            const [x, y, heading, vx, vy, boost, boosting] = shown.subarray(AT.cars + index * CAR_SIZE)
            return { seat: index, team: index % 2, name: seat.name, isMe: index === this.me, x, y, heading, vx, vy, boost, isBoosting: boosting === 1 }
        })
        const [x, y, vx, vy] = shown.subarray(AT.ball)

        return { phase: shown[AT.phase], ball: { x, y, vx, vy }, cars, pads: Array.from(shown.subarray(AT.pads), (ready) => ready === 1) }
    }

    hud(now: number): Hud {
        const view = this.current
        const isReady = view.length > 0

        return {
            status: this.status,
            isReady,
            isFull: this.isFull,
            isPlaying: this.me !== null,
            me: this.me,
            team: this.me === null ? null : this.me % 2,
            seats: this.seats,
            score: isReady ? [view[AT.score], view[AT.score + 1]] : [0, 0],
            clock: isReady ? Math.ceil(view[AT.clock] / 60) : 0,
            isOvertime: isReady && view[AT.overtime] === 1,
            phase: isReady ? view[AT.phase] : PHASE.kickoff,
            phaseSeconds: isReady ? view[AT.phaseTicks] / 60 : 0,
            boost: isReady && this.me !== null ? view[AT.cars + this.me * CAR_SIZE + 5] : 0,
            goal: this.goal && now - this.goal.at < GOAL_SECONDS * 1000 ? this.goal : null,
            result: this.result,
            stats: this.stats,
            ping: Math.round(this.ping),
        }
    }

    private connect() {
        const protocol = location.protocol === 'https:' ? 'wss' : 'ws'
        const socket = new WebSocket(`${protocol}://${location.host}/league/play`)
        socket.binaryType = 'arraybuffer'
        this.socket = socket

        socket.onmessage = (event) => {
            if (typeof event.data === 'string') return this.receive(JSON.parse(event.data))
            this.receiveSnapshot(new Uint8Array(event.data))
        }
        socket.onclose = () => {
            if (this.isStopped) return
            this.status = 'reconnecting'
            this.me = null
            this.onChange()
            this.timers.push(setTimeout(() => this.connect(), this.retryIn))
            this.retryIn = Math.min(this.retryIn * 2, 4000)
        }

        this.pinger ??= setInterval(() => this.send({ t: 'ping', at: performance.now() }), 2000)
    }

    private send(message: object | Uint8Array<ArrayBuffer>) {
        if (this.socket?.readyState !== WebSocket.OPEN) return
        this.socket.send(message instanceof Uint8Array ? message : JSON.stringify(message))
    }

    /** One tick: the viewer's input goes into the match and off to the server, and the match steps. */
    private tick(now: number) {
        const sim = this.sim!
        this.ticks++

        if (this.me !== null) {
            const input = this.wanted
            this.history[this.ticks % HISTORY] = input
            sim.setInput(this.me, input)

            if (!isSameInput(input, this.sent.input) || this.ticks - this.sent.tick >= KEEPALIVE) this.sendInput(input)
        }

        const happened = sim.step()
        this.previous = this.current
        this.current = sim.view()
        this.react(happened, now)
    }

    /** Sends an input, numbered with the tick it is for. */
    private sendInput(input: Input) {
        const sequence = this.ticks & 0xffff
        this.send(new Uint8Array([sequence & 0xff, sequence >> 8, input.flags, input.a & 0xff, input.b & 0xff]))
        this.sent = { input, tick: this.ticks }
    }

    /** Sounds and sparks for what the page's own copy of the match says just happened. */
    private react(happened: number, now: number) {
        const kicked = happened & EVENT.anyKick
        if (kicked) {
            const isMine = this.me !== null && (kicked & (EVENT.kick << this.me)) !== 0
            const [x, y] = this.current.subarray(AT.ball)
            this.effects.push({ kind: 'spark', x, y, at: now, team: Math.log2(kicked & -kicked) % 2 })
            this.onSound(isMine ? 'kick' : 'touch')
            if (isMine) navigator.vibrate?.(12)
        } else if (happened & EVENT.bounce) {
            this.onSound('bounce')
        }
        if (this.me !== null && happened & (EVENT.pad << this.me)) this.onSound('pad')
        if (happened & EVENT.kickoff) this.onSound('whistle')
    }

    /**
     * A snapshot is the match as the server had it, and which of the viewer's inputs it had by
     * then. The page takes the server's word for everything, replays the inputs the server
     * hadn't seen, and lets the difference from what it was showing fade out.
     */
    private receiveSnapshot(bytes: Uint8Array) {
        const sim = this.sim
        if (!sim || bytes[0] !== 1) return

        const [acked, age, seat] = [bytes[1] | (bytes[2] << 8), bytes[3], bytes[4]]
        const before = this.current.length ? this.shown() : null
        if (!sim.load(bytes.subarray(5))) return
        // A snapshot sent before the server heard that the viewer left still has its seat...
        this.me = seat === 0xff || this.name === null ? null : seat

        if (this.me !== null) {
            // The server has run `age` ticks since the input numbered `acked`. Every tick after those is still to come...
            const sequence = this.ticks & 0xffff
            let ahead = (sequence - (acked + age) + 1) & 0xffff
            // An age of 255 means the server has no recent input to count from, such as right after joining.
            if (ahead > 0x7fff || age === 0xff) ahead = 0
            for (let back = Math.min(ahead, MAX_REPLAY) - 1; back >= 0; back--) {
                sim.setInput(this.me, this.history[(this.ticks - back) % HISTORY])
                sim.step()
            }
        }

        this.current = sim.view()
        // A tick ago, everything was about one tick's travel back from here.
        this.previous = this.current.slice()
        for (const at of this.places()) {
            this.previous[at] -= this.current[at + (at === AT.ball ? 2 : 3)] / 60
            this.previous[at + 1] -= this.current[at + (at === AT.ball ? 3 : 4)] / 60
        }

        this.nudge = new Float32Array(this.current.length)
        if (!before) return this.onChange()
        const now = this.shown()
        for (const at of this.places()) {
            const [dx, dy] = [before[at] - now[at], before[at + 1] - now[at + 1]]
            if (Math.hypot(dx, dy) > SNAP) continue
            this.nudge[at] = dx
            this.nudge[at + 1] = dy
            if (at !== AT.ball) this.nudge[at + 2] = wrap(before[at + 2] - now[at + 2])
        }
    }

    /** Where the ball's and each car's x is in a view. Its y follows, and for a car, its heading. */
    private places() {
        const places = [AT.ball]
        for (let at = AT.cars; at < AT.pads; at += CAR_SIZE) places.push(at)
        return places
    }

    /** The view the frame being drawn shows: between the last two ticks, plus what is left of the last correction. */
    private shown(): Float32Array {
        const { current, previous, nudge, alpha } = this
        const shown = current.slice()
        if (previous.length !== current.length) return shown

        for (const at of this.places()) {
            const [dx, dy] = [current[at] - previous[at], current[at + 1] - previous[at + 1]]
            // Something that moved this far in a tick was put there, so it isn't drawn sliding over.
            const share = Math.hypot(dx, dy) > 60 ? 0 : 1 - alpha
            shown[at] = current[at] - dx * share + nudge[at]
            shown[at + 1] = current[at + 1] - dy * share + nudge[at + 1]
            if (at !== AT.ball) shown[at + 2] = current[at + 2] - wrap(current[at + 2] - previous[at + 2]) * share + nudge[at + 2]
        }

        return shown
    }

    private receive(message: ServerMessage) {
        const now = performance.now()

        switch (message.t) {
            case 'hello':
                this.status = 'open'
                this.retryIn = 500
                this.seats = seats(message.seats)
                this.me = message.you
                this.result = null
                this.goal = null
                this.sent = { input: IDLE, tick: -KEEPALIVE }
                if (message.you === null && this.name) this.join(this.name, this.team)
                break
            case 'seat':
                this.seats[message.seat] = { name: message.name, isBot: message.bot, goals: 0, assists: 0 }
                break
            case 'goal':
                this.scored(message, now)
                break
            case 'over':
                this.result = { score: message.score, winner: message.winner, seats: seats(message.seats) }
                this.onSound(this.me !== null && message.winner === this.me % 2 ? 'win' : 'over')
                break
            case 'match':
                this.seats = seats(message.seats)
                this.result = null
                break
            case 'stats':
                this.stats = message
                break
            case 'full':
                this.isFull = true
                this.name = null
                break
            case 'pong':
                this.ping = this.hasPing ? this.ping * 0.7 + (now - message.at) * 0.3 : now - message.at
                this.hasPing = true
                return
        }

        this.onChange()
    }

    private scored(message: Extract<ServerMessage, { t: 'goal' }>, now: number) {
        const { team, scorer, assist } = message
        if (scorer !== null && this.seats[scorer]) this.seats[scorer].goals++
        if (assist !== null && this.seats[assist]) this.seats[assist].assists++

        const isMine = this.me !== null && scorer === this.me
        this.goal = {
            team,
            scorer: scorer === null ? null : (this.seats[scorer]?.name ?? null),
            assist: assist === null ? null : (this.seats[assist]?.name ?? null),
            isMine,
            speed: message.speed,
            at: now,
        }

        // Team 0 shoots at the far end of the pitch, and team 1 at the near end.
        const pitch = this.pitch!
        this.effects.push({ kind: 'goal', x: team === 0 ? pitch.width : 0, y: pitch.height / 2, at: now, team })
        if (isMine) navigator.vibrate?.([40, 60, 120])
        this.onSound(this.me === null || this.me % 2 === team ? 'goal' : 'conceded')
    }
}
