import {
    Arena,
    CRAB,
    FROZEN,
    Gain,
    Result,
    Round,
    Rules,
    ServerMessage,
    Snapshot,
    Stats,
    decodeSnapshot,
} from './protocol'

/** How far behind the server's clock other players are drawn, so there is a snapshot on each side to draw between. */
const INTERPOLATION_DELAY = 85
const SNAPSHOTS_KEPT = 12
/** Inputs take until the server's next tick to apply and its next snapshot to show, on top of the trip there and back. */
const SERVER_DELAY = 30
/** The server's position for the viewer's player replaces the predicted one past this error, such as when a round starts. */
const SNAP_DISTANCE = 150
const STEERS_PER_SECOND = 30
const FEED_LENGTH = 4
const FEED_SECONDS = 5
const POINTS_PER_PINCH = 25

export type Person = { name: string; isBot: boolean }

export type Drawn = { id: number; x: number; y: number; vx: number; vy: number; flags: number; isMe: boolean }

export type Scene = { players: Drawn[]; focus: Drawn | null }

export type Effect = { kind: 'burst' | 'text'; x: number; y: number; at: number; text?: string }

export type FeedItem = { id: number; text: string; isMine: boolean; at: number }

export type ConnectionStatus = 'connecting' | 'open' | 'reconnecting'

export type Hud = {
    status: ConnectionStatus
    isFull: boolean
    isPlaying: boolean
    isCrab: boolean
    isRunning: boolean
    /** Seconds until the crabs hatch, while a round is starting. */
    hatchesIn: number
    /** Seconds until the round or the intermission ends. */
    secondsLeft: number
    crabs: number
    artisans: number
    /** How much of the dash has recovered, from 0 to 1. */
    dashCharge: number
    ping: number
    stats: Stats | null
    result: Result | null
    gain: Gain | null
    feed: FeedItem[]
    pinchedBy: string | null
}

export class Game {
    rules: Rules | null = null
    arena: Arena = { width: 2400, height: 1800, pillars: [] }
    round: Round = { running: false, hatches: 0, until: 0 }
    people = new Map<number, Person>()
    me: number | null = null
    status: ConnectionStatus = 'connecting'
    isFull = false
    stats: Stats | null = null
    result: Result | null = null
    gain: Gain | null = null
    ping = 60
    feed: FeedItem[] = []
    effects: Effect[] = []
    /** When the viewer's player was last pinched, and by whom, for the flash and the banner. */
    pinchedAt = -Infinity
    pinchedBy: string | null = null
    /** Called when something the page shows outside the canvas changed. */
    onChange = () => {}
    /** Called for each thing worth a sound. */
    onSound = (_sound: 'pinch' | 'pinched' | 'dash' | 'round' | 'end') => {}

    private socket: WebSocket | null = null
    private isStopped = false
    private retryIn = 500
    private timers: ReturnType<typeof setTimeout>[] = []
    private pinger: ReturnType<typeof setInterval> | null = null
    private name: string | null = null
    private snapshots: Snapshot[] = []
    /** The least a snapshot's arrival has been ahead of its time, which is how far this clock is ahead of the server's. */
    private clockOffset = Infinity
    private hasPing = false
    private own = { x: 0, y: 0, vx: 0, vy: 0, facingX: 0, facingY: 1, isPlaced: false }
    private dash = { until: 0, x: 0, y: 1, lockedUntil: 0 }
    /** Where the viewer's player was predicted to be, for comparing with what the server says later. */
    private history: { at: number; x: number; y: number }[] = []
    private steer = { x: 0, y: 0 }
    private sentSteer = { x: 0, y: 0, at: 0 }
    private nextFeedId = 1

    constructor(private key: string) {}

    connect() {
        const protocol = location.protocol === 'https:' ? 'wss' : 'ws'
        const socket = new WebSocket(`${protocol}://${location.host}/play`)
        socket.binaryType = 'arraybuffer'
        this.socket = socket

        socket.onmessage = (event) => {
            if (typeof event.data === 'string') return this.receive(JSON.parse(event.data))
            this.receiveSnapshot(decodeSnapshot(event.data))
        }
        socket.onclose = () => {
            if (this.isStopped) return
            this.status = 'reconnecting'
            this.me = null
            this.onChange()
            this.timers.push(setTimeout(() => this.connect(), this.retryIn))
            this.retryIn = Math.min(this.retryIn * 2, 4000)
        }

        this.pinger ??= setInterval(() => this.sendPing(), 2000)
    }

    stop() {
        this.isStopped = true
        this.timers.forEach(clearTimeout)
        if (this.pinger) clearInterval(this.pinger)
        this.socket?.close()
    }

    /** Joins the round as `name`, now and again after every reconnect. */
    join(name: string) {
        this.name = name
        this.send({ t: 'join', name, key: this.key })
    }

    /** Leaves the round for a bot to fill and goes back to watching, without joining again after a reconnect. */
    leave() {
        this.name = null
        this.me = null
        this.gain = null
        this.own.isPlaced = false
        this.steer = { x: 0, y: 0 }
        this.send({ t: 'leave' })
        this.onChange()
    }

    /** Points the viewer's player the way to go, as a vector no longer than 1. */
    setSteer(x: number, y: number) {
        const length = Math.hypot(x, y)
        const scale = length > 1 ? 1 / length : 1
        this.steer = { x: x * scale, y: y * scale }
    }

    startDash() {
        const now = performance.now()
        const rules = this.rules
        const mine = this.mine()
        if (!rules || !mine || mine.flags & FROZEN || now < this.dash.lockedUntil || this.latest()!.dashIn > 0) return

        const length = Math.hypot(this.steer.x, this.steer.y)
        const [x, y] = length > 0.01 ? [this.steer.x / length, this.steer.y / length] : [this.own.facingX, this.own.facingY]
        const cooldown = mine.flags & CRAB ? rules.crabDashCooldown : rules.artisanDashCooldown
        this.dash = { until: now + rules.dashSeconds * 1000, x, y, lockedUntil: now + cooldown * 1000 }
        this.send({ t: 'dash' })
        this.onSound('dash')
    }

    /** Advances the viewer's own player by `dt` seconds, ahead of the server, and sends where it is steering. */
    advance(now: number, dt: number) {
        this.predict(now, dt)

        const { x, y } = this.steer
        const changed = Math.hypot(x - this.sentSteer.x, y - this.sentSteer.y)
        const stopped = x === 0 && y === 0 && changed > 0
        if (changed > 0.02 && (stopped || now - this.sentSteer.at >= 1000 / STEERS_PER_SECOND)) {
            this.send({ t: 'steer', x: round(x), y: round(y) })
            this.sentSteer = { x, y, at: now }
        }

        if (this.effects.length && now - this.effects[0].at > 1000) this.effects.shift()
    }

    /** Everyone in view, where they are at `now`. */
    scene(now: number): Scene {
        const snapshots = this.snapshots
        if (!snapshots.length) return { players: [], focus: null }

        // Find the snapshots on each side of the moment being drawn...
        const at = now - this.clockOffset - INTERPOLATION_DELAY
        let index = snapshots.length - 1
        while (index > 0 && snapshots[index - 1].time >= at) index--
        const to = snapshots[index]
        const from = snapshots[index - 1] ?? to
        const span = to.time - from.time
        const t = span > 0 ? Math.min(Math.max((at - from.time) / span, 0), 1) : 1

        const latest = snapshots[snapshots.length - 1]
        const players: Drawn[] = []
        for (const [id, after] of to.players) {
            if (id === this.me && this.own.isPlaced) {
                const flags = latest.players.get(id)?.flags ?? after.flags
                players.push({ id, x: this.own.x, y: this.own.y, vx: this.own.vx, vy: this.own.vy, flags, isMe: true })
                continue
            }

            let before = from.players.get(id) ?? after
            // Someone who moved this far between snapshots was placed there, such as when a round starts...
            if (Math.hypot(after.x - before.x, after.y - before.y) > SNAP_DISTANCE) before = after
            players.push({
                id,
                x: before.x + (after.x - before.x) * t,
                y: before.y + (after.y - before.y) * t,
                vx: span > 0 ? ((after.x - before.x) / span) * 1000 : 0,
                vy: span > 0 ? ((after.y - before.y) / span) * 1000 : 0,
                flags: after.flags,
                isMe: false,
            })
        }

        const focusId = this.me ?? latest.focus
        return { players, focus: players.find((player) => player.id === focusId) ?? null }
    }

    /** Where the nearest player of the other side is, when the server says. */
    nearest() {
        return this.me === null ? null : (this.latest()?.nearest ?? null)
    }

    /** The server's clock now, in milliseconds. */
    serverTime(now: number) {
        return now - this.clockOffset
    }

    hud(now: number): Hud {
        const latest = this.latest()
        const mine = this.mine()
        const serverTime = this.serverTime(now)
        const isCrab = !!mine && (mine.flags & CRAB) !== 0
        const cooldown = this.rules ? (isCrab ? this.rules.crabDashCooldown : this.rules.artisanDashCooldown) : 1
        const dashIn = Math.max(latest?.dashIn ?? 0, (this.dash.lockedUntil - now) / 1000)

        return {
            status: this.status,
            isFull: this.isFull,
            isPlaying: this.me !== null,
            isCrab,
            isRunning: this.round.running,
            hatchesIn: this.round.running && latest ? Math.max(0, (this.round.hatches - serverTime) / 1000) : 0,
            secondsLeft: latest ? Math.max(0, (this.round.until - serverTime) / 1000) : 0,
            crabs: latest?.crabs ?? this.stats?.crabs ?? 0,
            artisans: latest?.artisans ?? this.stats?.artisans ?? 0,
            dashCharge: 1 - Math.min(Math.max(dashIn / cooldown, 0), 1),
            ping: Math.round(this.ping),
            stats: this.stats,
            result: this.result,
            gain: this.gain,
            feed: this.feed.filter((item) => now - item.at < FEED_SECONDS * 1000),
            pinchedBy: now - this.pinchedAt < 2500 ? this.pinchedBy : null,
        }
    }

    private latest(): Snapshot | undefined {
        return this.snapshots[this.snapshots.length - 1]
    }

    /** The viewer's own player, as the server last saw it. */
    private mine() {
        return this.me === null ? undefined : this.latest()?.players.get(this.me)
    }

    /**
     * Times the trip to the server and back, and tells the server which moment of its clock this
     * screen shows other players at, so it judges this player's pinches by what they saw.
     */
    private sendPing() {
        const now = performance.now()
        const seen = Number.isFinite(this.clockOffset) ? Math.round(now - this.clockOffset - INTERPOLATION_DELAY) : undefined
        this.send({ t: 'ping', at: now, seen })
    }

    private send(message: object) {
        if (this.socket?.readyState === WebSocket.OPEN) this.socket.send(JSON.stringify(message))
    }

    private receive(message: ServerMessage) {
        const now = performance.now()

        switch (message.t) {
            case 'hello':
                this.status = 'open'
                this.retryIn = 500
                this.rules = message.rules
                this.arena = message.arena
                this.round = message.round
                this.people = new Map(message.people.map(([id, name, isBot]) => [id, { name, isBot }]))
                this.me = null
                this.snapshots = []
                this.clockOffset = Infinity
                this.own.isPlaced = false
                if (this.name) this.join(this.name)
                break
            case 'you':
                // A join the server answered after the viewer left is left at once...
                if (this.name === null) {
                    this.send({ t: 'leave' })
                    break
                }
                this.me = message.id
                this.isFull = false
                this.own.isPlaced = false
                this.sendPing()
                break
            case 'full':
                this.isFull = true
                this.name = null
                break
            case 'join':
                this.people.set(message.id, { name: message.name, isBot: message.bot })
                return
            case 'leave':
                this.people.delete(message.id)
                return
            case 'pinch':
                this.pinched(message.by, message.who, now)
                break
            case 'hatch':
                this.addToFeed(`${this.nameOf(message.id)} hatched into a crab`, message.id === this.me, now)
                break
            case 'round':
                this.arena = message.arena
                this.round = message.round
                this.result = null
                this.gain = null
                this.own.isPlaced = false
                this.dash = { ...this.dash, until: 0, lockedUntil: 0 }
                this.onSound('round')
                break
            case 'end':
                this.round = message.round
                this.result = message
                this.onSound('end')
                break
            case 'gain':
                this.gain = message
                break
            case 'stats':
                this.stats = message
                break
            case 'pong':
                this.ping = this.hasPing ? this.ping * 0.7 + (now - message.at) * 0.3 : now - message.at
                this.hasPing = true
                return
        }

        this.onChange()
    }

    private receiveSnapshot(snapshot: Snapshot) {
        const now = performance.now()
        // The offset creeps up between snapshots, so it recovers if the server's clock falls behind...
        this.clockOffset = Math.min(this.clockOffset + 0.25, now - snapshot.time)
        this.snapshots.push(snapshot)
        if (this.snapshots.length > SNAPSHOTS_KEPT) this.snapshots.shift()

        this.reconcile(snapshot, now)
    }

    private pinched(by: number, who: number, now: number) {
        const victim = this.latest()?.players.get(who)
        if (victim) this.effects.push({ kind: 'burst', x: victim.x, y: victim.y, at: now })

        const isMine = by === this.me || who === this.me
        this.addToFeed(`${this.nameOf(by)} pinched ${this.nameOf(who)}`, isMine, now)

        if (who === this.me) {
            this.pinchedAt = now
            this.pinchedBy = this.nameOf(by)
            this.dash = { ...this.dash, until: 0, lockedUntil: 0 }
            navigator.vibrate?.(150)
            this.onSound('pinched')
        } else if (by === this.me) {
            if (victim) this.effects.push({ kind: 'text', x: victim.x, y: victim.y, at: now, text: `+${POINTS_PER_PINCH}` })
            navigator.vibrate?.(40)
            this.onSound('pinch')
        } else if (victim) {
            this.onSound('pinch')
        }
    }

    private nameOf(id: number) {
        return id === this.me ? 'You' : (this.people.get(id)?.name ?? 'Someone')
    }

    private addToFeed(text: string, isMine: boolean, at: number) {
        this.feed = [{ id: this.nextFeedId++, text, isMine, at }, ...this.feed].slice(0, FEED_LENGTH)
    }

    /** Moves the viewer's player the way the server will, so it responds without waiting for the server. */
    private predict(now: number, dt: number) {
        const rules = this.rules
        const mine = this.mine()
        if (!rules || !mine) return

        const own = this.own
        if (!own.isPlaced) {
            Object.assign(own, { x: mine.x, y: mine.y, vx: 0, vy: 0, isPlaced: true })
            this.history = []
        }

        if (mine.flags & FROZEN) {
            const pull = Math.min(1, dt * 12)
            Object.assign(own, { x: own.x + (mine.x - own.x) * pull, y: own.y + (mine.y - own.y) * pull, vx: 0, vy: 0 })
        } else {
            const speed = mine.flags & CRAB ? rules.crabSpeed : rules.artisanSpeed
            const isDashing = now < this.dash.until
            const wantedX = isDashing ? this.dash.x * speed * rules.dashBoost : this.steer.x * speed
            const wantedY = isDashing ? this.dash.y * speed * rules.dashBoost : this.steer.y * speed
            const ease = 1 - Math.exp(-rules.acceleration * dt)
            own.vx += (wantedX - own.vx) * ease
            own.vy += (wantedY - own.vy) * ease
            own.x += own.vx * dt
            own.y += own.vy * dt
            this.contain(rules.radius)

            const pace = Math.hypot(own.vx, own.vy)
            if (pace > 20) [own.facingX, own.facingY] = [own.vx / pace, own.vy / pace]
        }

        this.history.push({ at: now, x: own.x, y: own.y })
        while (this.history.length > 120) this.history.shift()
    }

    /** Keeps the viewer's player out of the walls and pillars, as the server's arena does. */
    private contain(radius: number) {
        const own = this.own
        for (const [x, y, r] of this.arena.pillars) {
            const [dx, dy] = [own.x - x, own.y - y]
            const reach = r + radius
            const distance = Math.max(Math.hypot(dx, dy), 0.001)
            if (distance >= reach) continue

            const [nx, ny] = [dx / distance, dy / distance]
            own.x = x + nx * reach
            own.y = y + ny * reach
            const inward = own.vx * nx + own.vy * ny
            if (inward < 0) {
                own.vx -= inward * nx
                own.vy -= inward * ny
            }
        }

        if (own.x < radius || own.x > this.arena.width - radius) {
            own.x = Math.min(Math.max(own.x, radius), this.arena.width - radius)
            own.vx = 0
        }
        if (own.y < radius || own.y > this.arena.height - radius) {
            own.y = Math.min(Math.max(own.y, radius), this.arena.height - radius)
            own.vy = 0
        }
    }

    /** Nudges the predicted player toward where the server had it, compared at the moment the server was describing. */
    private reconcile(snapshot: Snapshot, now: number) {
        const server = this.me === null ? undefined : snapshot.players.get(this.me)
        if (!server || !this.own.isPlaced) return

        const then = now - this.ping - SERVER_DELAY
        const past = this.history.find((entry) => entry.at >= then) ?? this.history[this.history.length - 1]
        if (!past) return

        const [errorX, errorY] = [server.x - past.x, server.y - past.y]
        if (Math.hypot(errorX, errorY) > SNAP_DISTANCE) {
            Object.assign(this.own, { x: server.x, y: server.y, vx: 0, vy: 0 })
            this.history = []
            return
        }

        const [shiftX, shiftY] = [errorX * 0.1, errorY * 0.1]
        this.own.x += shiftX
        this.own.y += shiftY
        for (const entry of this.history) {
            entry.x += shiftX
            entry.y += shiftY
        }
    }
}

function round(value: number) {
    return Math.round(value * 100) / 100
}
