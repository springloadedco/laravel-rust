import { Palette } from '../exhibits/palette'
import { STICK_RADIUS } from '../input/stick'
import { Controls } from './controls'
import { Drawn, Effect, League, Scene } from './league'
import { Pitch } from './sim'

/** What the page's stylesheets set for the canvas, for light and for dark: game.css and league.css. */
const PAINT = [
    'outside',
    'wall',
    'ink',
    'paper',
    'pitch-0',
    'pitch-1',
    'team-0',
    'team-0-ink',
    'team-1',
    'team-1-ink',
    'ball',
    'pad',
] as const

type Paint = Record<(typeof PAINT)[number], string>

/** The cars' and the ball's outlines and the boost's flame, the same on light and dark. */
const OUTLINE = '#231f20'
const FLAME = '#f4581c'

/** The view never zooms out past this, so cars stay big enough to see on a phone. */
const MIN_SCALE = 0.52
/** Room for the scoreboard at the top of the screen and the status line at the bottom, in pixels, when the whole pitch is in view. */
const SCOREBOARD = 64
const STATUS_LINE = 26
/** How far past the walls, in pixels, a view that follows the car may show at the top and bottom of the screen. */
const CONTROLS = 70
/** How far past the walls the view shows. */
const MARGIN = 28
const FONT = "Satoshi, 'Satoshi Fallback: Arial', Arial, sans-serif"

type Point = { x: number; y: number }

const teamColor = (paint: Paint, team: number) => (team === 0 ? paint['team-0'] : paint['team-1'])
const teamInk = (paint: Paint, team: number) => (team === 0 ? paint['team-0-ink'] : paint['team-1-ink'])
const halfColor = (paint: Paint, team: number) => (team === 0 ? paint['pitch-0'] : paint['pitch-1'])

function circle(c: CanvasRenderingContext2D, x: number, y: number, radius: number) {
    c.beginPath()
    c.arc(x, y, radius, 0, Math.PI * 2)
}

/** The middle of a view `view` long that shows `center`, without showing past `low` or `high`. */
function bound(center: number, view: number, low: number, high: number) {
    if (view >= high - low) return (low + high) / 2
    return Math.min(Math.max(center, low + view / 2), high - view / 2)
}

/**
 * Draws the match. A screen big enough shows the whole pitch. A phone's follows the viewer's
 * car, and a phone held upright sees the pitch turned so that it runs up the screen. Either
 * way, the viewer's team shoots toward the right or the top.
 */
export class Renderer {
    private context: CanvasRenderingContext2D
    private palette: Palette<(typeof PAINT)[number]>
    private paint = {} as Paint
    private camera = { x: 0, y: 0, angle: NaN }
    private trail: (Point & { at: number; speed: number })[] = []
    /** Where a spot on the pitch is on the screen. Set every frame. */
    private project = (x: number, y: number): Point => ({ x, y })

    constructor(
        private canvas: HTMLCanvasElement,
        private league: League,
        private controls: Controls,
    ) {
        this.context = canvas.getContext('2d')!
        this.palette = new Palette(canvas, PAINT)
    }

    draw(now: number, dt: number) {
        const { canvas, context: c, league } = this
        const paint = (this.paint = this.palette.at(now))
        const ratio = Math.min(window.devicePixelRatio || 1, 2.5)
        const [width, height] = [canvas.clientWidth, canvas.clientHeight]
        if (canvas.width !== Math.round(width * ratio) || canvas.height !== Math.round(height * ratio)) {
            canvas.width = Math.round(width * ratio)
            canvas.height = Math.round(height * ratio)
        }
        c.setTransform(ratio, 0, 0, ratio, 0, 0)
        c.fillStyle = paint.outside
        c.fillRect(0, 0, width, height)

        const pitch = league.pitch
        const scene = league.scene()
        if (!pitch || !scene) return

        const me = scene.cars.find((car) => car.isMe) ?? null
        const isUpright = height > width
        const angle = (isUpright ? -Math.PI / 2 : 0) + (me?.team === 1 ? Math.PI : 0)
        const room = height - SCOREBOARD - STATUS_LINE
        const [along, across] = isUpright ? [room, width] : [width, room]
        const fit = Math.min(along / (pitch.width + 2 * (pitch.goalDepth + MARGIN)), across / (pitch.height + 2 * MARGIN))
        const isWhole = fit >= MIN_SCALE
        const scale = Math.max(fit, MIN_SCALE)
        const center = { x: width / 2, y: isWhole ? SCOREBOARD + room / 2 : height / 2 }
        // How much of the pitch the screen shows, along it and across it.
        const view = isUpright ? { x: height / scale, y: width / scale } : { x: width / scale, y: height / scale }

        const aim = { x: pitch.width / 2, y: pitch.height / 2 }
        if (!isWhole) {
            // The view may go further past the walls at the top and bottom of the screen, where the scoreboard and the buttons are.
            const past = isUpright ? { x: MARGIN + CONTROLS / scale, y: MARGIN } : { x: MARGIN, y: MARGIN + CONTROLS / scale }
            // Look from the car toward the ball, but never so far that the car leaves the view...
            const focus = me ?? scene.ball
            const lead = (ball: number, at: number, room: number) => Math.min(Math.max((ball - at) * 0.4, -room), room)
            const [x, y] = [focus.x + lead(scene.ball.x, focus.x, view.x * 0.26), focus.y + lead(scene.ball.y, focus.y, view.y * 0.26)]
            aim.x = bound(x, view.x, -pitch.goalDepth - past.x, pitch.width + pitch.goalDepth + past.x)
            aim.y = bound(y, view.y, -past.y, pitch.height + past.y)
        }
        const camera = this.camera
        const follow = camera.angle === angle ? 1 - Math.exp(-dt * 9) : 1
        camera.x += (aim.x - camera.x) * follow
        camera.y += (aim.y - camera.y) * follow
        camera.angle = angle

        const [cos, sin] = [Math.cos(angle), Math.sin(angle)]
        this.project = (x, y) => {
            const [dx, dy] = [x - camera.x, y - camera.y]
            return { x: center.x + (dx * cos - dy * sin) * scale, y: center.y + (dx * sin + dy * cos) * scale }
        }
        this.controls.viewAngle = angle
        this.controls.anchor = me ? this.project(me.x, me.y) : center

        c.save()
        c.translate(center.x, center.y)
        c.scale(scale, scale)
        c.rotate(angle)
        c.translate(-camera.x, -camera.y)
        this.drawPitch(pitch)
        this.drawPads(pitch, scene)
        this.drawTrail(scene, pitch, now)
        for (const car of scene.cars) this.drawCar(car, pitch, now)
        this.drawBall(scene, pitch)
        for (const effect of league.effects) this.drawEffect(effect, pitch, now)
        c.restore()

        for (const car of scene.cars) this.drawName(car, pitch, scale)
        if (!isWhole) this.drawBallArrow(scene, width, height)
        this.drawStick()
    }

    private drawPitch(pitch: Pitch) {
        const { context: c, paint } = this
        const { width, height, corner, goalHalf, goalDepth } = pitch
        const middle = height / 2

        // Each half is a flat block in the colour of the team that defends it, so the halfway line is where they meet...
        c.save()
        c.beginPath()
        c.roundRect(0, 0, width, height, corner)
        c.clip()
        for (const team of [0, 1]) {
            c.fillStyle = halfColor(paint, team)
            c.fillRect(team * (width / 2), 0, width / 2, height)
        }

        c.strokeStyle = paint.wall
        c.lineWidth = 3
        circle(c, width / 2, middle, 130)
        c.stroke()
        for (const end of [0, width]) c.strokeRect(end - 250, middle - goalHalf - 110, 500, (goalHalf + 110) * 2)
        c.restore()

        c.strokeStyle = paint.wall
        c.lineWidth = 6
        c.beginPath()
        c.roundRect(0, 0, width, height, corner)
        c.stroke()

        // Each goal: its floor in the color of the team that defends it, its net, and its three walls.
        for (const team of [0, 1]) {
            const [line, back] = team === 0 ? [0, -goalDepth] : [width, width + goalDepth]
            c.fillStyle = teamColor(paint, team)
            c.fillRect(Math.min(line, back), middle - goalHalf, goalDepth, goalHalf * 2)
            // The wall drawn across the mouth comes off again.
            c.fillStyle = halfColor(paint, team)
            c.fillRect(line - 4, middle - goalHalf, 8, goalHalf * 2)

            c.strokeStyle = teamInk(paint, team)
            c.globalAlpha = 0.28
            c.lineWidth = 1.5
            c.beginPath()
            for (let y = middle - goalHalf + 25; y < middle + goalHalf; y += 25) {
                c.moveTo(line, y)
                c.lineTo(back, y)
            }
            for (let step = 22.5; step < goalDepth; step += 22.5) {
                const x = line + Math.sign(back - line) * step
                c.moveTo(x, middle - goalHalf)
                c.lineTo(x, middle + goalHalf)
            }
            c.stroke()
            c.globalAlpha = 1

            c.strokeStyle = paint.wall
            c.lineWidth = 6
            c.lineJoin = 'round'
            c.lineCap = 'round'
            c.beginPath()
            c.moveTo(line, middle - goalHalf)
            c.lineTo(back, middle - goalHalf)
            c.lineTo(back, middle + goalHalf)
            c.lineTo(line, middle + goalHalf)
            c.stroke()
        }
    }

    /** A pad that is ready is a disc of Energy. One that was taken is its outline until it comes back. */
    private drawPads(pitch: Pitch, scene: Scene) {
        const { context: c, paint } = this
        c.strokeStyle = paint.wall
        c.lineWidth = 3
        pitch.pads.forEach(({ x, y, isBig }, pad) => {
            circle(c, x, y, isBig ? 22 : 12)
            if (!scene.pads[pad]) {
                c.globalAlpha = 0.25
                c.stroke()
                c.globalAlpha = 1
                return
            }

            c.fillStyle = paint.pad
            c.fill()
            c.stroke()
        })
    }

    /** A fast ball leaves a streak behind it. */
    private drawTrail(scene: Scene, pitch: Pitch, now: number) {
        const { context: c, paint } = this
        const { x, y, vx, vy } = scene.ball
        this.trail.push({ x, y, at: now, speed: Math.hypot(vx, vy) })
        while (this.trail.length && now - this.trail[0].at > 220) this.trail.shift()

        c.fillStyle = paint.ink
        for (const spot of this.trail) {
            const age = (now - spot.at) / 220
            const strength = Math.min(Math.max((spot.speed - 450) / 700, 0), 1)
            if (strength === 0) continue
            c.globalAlpha = 0.14 * strength * (1 - age)
            circle(c, spot.x, spot.y, pitch.ballRadius * (1 - age * 0.5))
            c.fill()
        }
        c.globalAlpha = 1
    }

    private drawBall(scene: Scene, pitch: Pitch) {
        const { context: c, paint } = this
        const { x, y } = scene.ball
        const radius = pitch.ballRadius

        c.fillStyle = paint.ball
        c.strokeStyle = OUTLINE
        c.lineWidth = 3
        circle(c, x, y, radius)
        c.fill()
        c.stroke()

        // Its markings turn as it rolls.
        c.save()
        c.translate(x, y)
        circle(c, 0, 0, radius - 2)
        c.clip()
        c.fillStyle = OUTLINE
        for (const [spin, offset] of [[x / radius, 0], [y / radius, Math.PI / 2]]) {
            for (const side of [0, Math.PI]) {
                const turn = spin + offset + side
                circle(c, Math.cos(turn) * radius * 0.62, Math.sin(turn * 1.3) * radius * 0.62, radius * 0.24)
                c.fill()
            }
        }
        c.restore()
    }

    private drawCar(car: Drawn, pitch: Pitch, now: number) {
        const { context: c, paint } = this
        const [half, radius] = [pitch.carHalf + pitch.carRadius, pitch.carRadius]

        c.save()
        c.translate(car.x, car.y)
        // The viewer's car drives on a disc of Energy.
        if (car.isMe) {
            c.fillStyle = paint.pad
            c.strokeStyle = OUTLINE
            c.lineWidth = 2.5
            circle(c, 0, 0, half + 13)
            c.fill()
            c.stroke()
        }
        c.rotate(car.heading)

        if (car.isBoosting) {
            const flame = 26 + 12 * Math.sin(now / 28 + car.seat * 2)
            c.fillStyle = FLAME
            c.beginPath()
            c.moveTo(-half + 4, -radius * 0.6)
            c.lineTo(-half - flame, 0)
            c.lineTo(-half + 4, radius * 0.6)
            c.fill()
            c.fillStyle = paint.pad
            c.beginPath()
            c.moveTo(-half + 4, -radius * 0.3)
            c.lineTo(-half - flame * 0.55, 0)
            c.lineTo(-half + 4, radius * 0.3)
            c.fill()
        }

        c.fillStyle = OUTLINE
        for (const [x, y] of [[-19, -radius - 2], [-19, radius - 4], [15, -radius - 2], [15, radius - 4]]) {
            c.beginPath()
            c.roundRect(x - 6, y, 14, 6, 2)
            c.fill()
        }

        c.fillStyle = teamColor(paint, car.team)
        c.strokeStyle = OUTLINE
        c.lineWidth = 2.5
        c.beginPath()
        c.roundRect(-half, -radius, half * 2, radius * 2, [9, 14, 14, 9])
        c.fill()
        c.stroke()

        // The windshield, in the ink that reads on the team's colour.
        c.fillStyle = teamInk(paint, car.team)
        c.beginPath()
        c.roundRect(-2, -radius + 5, 15, radius * 2 - 10, 5)
        c.fill()
        c.restore()
    }

    /** Names are drawn on the screen, not on the pitch, so they stay the right way up. */
    private drawName(car: Drawn, pitch: Pitch, scale: number) {
        const { context: c, paint } = this
        const at = this.project(car.x, car.y)

        c.font = `${car.isMe ? 700 : 500} ${car.isMe ? 13 : 12}px ${FONT}`
        c.textAlign = 'center'
        c.textBaseline = 'alphabetic'
        c.lineJoin = 'round'
        c.lineWidth = 3.5
        c.strokeStyle = paint.paper
        c.fillStyle = paint.ink
        const y = at.y - (pitch.carHalf + pitch.carRadius + (car.isMe ? 15 : 4)) * scale - 5
        c.strokeText(car.isMe ? 'You' : car.name, at.x, y)
        c.fillText(car.isMe ? 'You' : car.name, at.x, y)
    }

    private drawEffect(effect: Effect, pitch: Pitch, now: number) {
        const { context: c, paint } = this
        const age = now - effect.at

        if (effect.kind === 'spark') {
            const t = age / 320
            if (t >= 1) return
            c.strokeStyle = paint.ink
            c.globalAlpha = 0.6 * (1 - t)
            c.lineWidth = 4 * (1 - t)
            circle(c, effect.x, effect.y, pitch.ballRadius + 46 * t)
            c.stroke()
            c.globalAlpha = 1
            return
        }

        // A goal bursts out of the net, back into the pitch.
        const t = age / 1500
        if (t >= 1) return
        const inward = effect.x === 0 ? 0 : Math.PI
        for (let i = 0; i < 44; i++) {
            const direction = inward + (((i * 0.618) % 1) - 0.5) * 2.6
            const travel = (220 + ((i * 97) % 420)) * (1 - (1 - t) ** 2)
            c.fillStyle = i % 3 === 0 ? paint.pad : teamColor(paint, effect.team)
            c.globalAlpha = 1 - t
            circle(c, effect.x + Math.cos(direction) * travel, effect.y + Math.sin(direction) * travel, (5 + (i % 5) * 2) * (1 - t * 0.6))
            c.fill()
        }
        c.globalAlpha = 1
    }

    /** With the ball out of view, an arrow at the edge of the screen points to it. */
    private drawBallArrow(scene: Scene, width: number, height: number) {
        const ball = this.project(scene.ball.x, scene.ball.y)
        const margin = 26
        if (ball.x > 0 && ball.x < width && ball.y > 0 && ball.y < height) return

        const at = { x: Math.min(Math.max(ball.x, margin), width - margin), y: Math.min(Math.max(ball.y, margin + 60), height - margin) }
        const c = this.context
        c.save()
        c.translate(at.x, at.y)
        c.rotate(Math.atan2(ball.y - at.y, ball.x - at.x))
        c.fillStyle = this.paint.ball
        c.strokeStyle = OUTLINE
        c.lineWidth = 2
        c.beginPath()
        c.moveTo(16, 0)
        c.lineTo(-9, -12)
        c.lineTo(-3, 0)
        c.lineTo(-9, 12)
        c.closePath()
        c.fill()
        c.stroke()
        c.restore()
    }

    private drawStick() {
        const { origin, x, y } = this.controls.stick
        if (!origin) return

        const c = this.context
        c.fillStyle = c.strokeStyle = this.paint.ink
        c.lineWidth = 2
        circle(c, origin.x, origin.y, STICK_RADIUS + 14)
        c.globalAlpha = 0.08
        c.fill()
        c.globalAlpha = 0.35
        c.stroke()
        c.globalAlpha = 0.5
        circle(c, origin.x + x * STICK_RADIUS, origin.y + y * STICK_RADIUS, 26)
        c.fill()
        c.globalAlpha = 1
    }
}
