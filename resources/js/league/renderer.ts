import { STICK_RADIUS } from '../input/stick'
import { Controls } from './controls'
import { Drawn, Effect, League, Scene, TEAMS } from './league'
import { Pitch } from './sim'

const COLORS = {
    outside: '#08080c',
    floor: '#15151d',
    stripe: '#191923',
    line: 'rgba(255, 255, 255, 0.13)',
    wall: 'rgba(244, 237, 228, 0.6)',
    ball: '#f4ede4',
    ink: '#16161d',
    boost: '#ffd23f',
}

/** The view never zooms out past this, so cars stay big enough to see on a phone. */
const MIN_SCALE = 0.52
/** Room for the scoreboard at the top of the screen and the status line at the bottom, in pixels, when the whole pitch is in view. */
const SCOREBOARD = 64
const STATUS_LINE = 26
/** How far past the walls, in pixels, a view that follows the car may show at the top and bottom of the screen. */
const CONTROLS = 70
/** How far past the walls the view shows. */
const MARGIN = 28
const FONT = 'ui-rounded, ui-sans-serif, system-ui, sans-serif'

type Point = { x: number; y: number }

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
    }

    draw(now: number, dt: number) {
        const { canvas, context: c, league } = this
        const ratio = Math.min(window.devicePixelRatio || 1, 2.5)
        const [width, height] = [canvas.clientWidth, canvas.clientHeight]
        if (canvas.width !== Math.round(width * ratio) || canvas.height !== Math.round(height * ratio)) {
            canvas.width = Math.round(width * ratio)
            canvas.height = Math.round(height * ratio)
        }
        c.setTransform(ratio, 0, 0, ratio, 0, 0)
        c.fillStyle = COLORS.outside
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
        this.drawPads(pitch, scene, now)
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
        const c = this.context
        const { width, height, corner, goalHalf, goalDepth } = pitch
        const middle = height / 2

        c.save()
        c.beginPath()
        c.roundRect(0, 0, width, height, corner)
        c.fillStyle = COLORS.floor
        c.fill()
        c.clip()

        // Mown stripes, and each team's color fading out from the goal it defends...
        c.fillStyle = COLORS.stripe
        for (let x = 0; x < width; x += 300) c.fillRect(x, 0, 150, height)
        for (const team of [0, 1]) {
            const end = team === 0 ? 0 : width
            const tint = c.createLinearGradient(end, 0, width / 2, 0)
            tint.addColorStop(0, `${TEAMS[team].color}30`)
            tint.addColorStop(1, `${TEAMS[team].color}00`)
            c.fillStyle = tint
            c.fillRect(Math.min(end, width / 2), 0, width / 2, height)
        }

        c.strokeStyle = COLORS.line
        c.lineWidth = 4
        c.beginPath()
        c.moveTo(width / 2, 0)
        c.lineTo(width / 2, height)
        c.stroke()
        circle(c, width / 2, middle, 130)
        c.stroke()
        for (const end of [0, width]) c.strokeRect(end - 250, middle - goalHalf - 110, 500, (goalHalf + 110) * 2)
        c.restore()

        c.strokeStyle = COLORS.wall
        c.lineWidth = 5
        c.beginPath()
        c.roundRect(0, 0, width, height, corner)
        c.stroke()

        // Each goal: its floor, its net, and its three walls, in the color of the team that defends it.
        for (const team of [0, 1]) {
            const [line, back] = team === 0 ? [0, -goalDepth] : [width, width + goalDepth]
            c.fillStyle = TEAMS[team].dark
            c.fillRect(Math.min(line, back), middle - goalHalf, goalDepth, goalHalf * 2)
            // The wall drawn across the mouth comes off again.
            c.fillStyle = COLORS.floor
            c.fillRect(line - 4, middle - goalHalf, 8, goalHalf * 2)

            c.strokeStyle = 'rgba(255, 255, 255, 0.16)'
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

            c.strokeStyle = TEAMS[team].color
            c.lineWidth = 7
            c.lineJoin = 'round'
            c.beginPath()
            c.moveTo(line, middle - goalHalf)
            c.lineTo(back, middle - goalHalf)
            c.lineTo(back, middle + goalHalf)
            c.lineTo(line, middle + goalHalf)
            c.stroke()

            c.fillStyle = '#fff'
            for (const side of [-1, 1]) {
                circle(c, line, middle + goalHalf * side, 7)
                c.fill()
            }
        }
    }

    private drawPads(pitch: Pitch, scene: Scene, now: number) {
        const c = this.context
        pitch.pads.forEach(({ x, y, isBig }, pad) => {
            const radius = isBig ? 21 : 11
            if (!scene.pads[pad]) {
                c.strokeStyle = 'rgba(255, 210, 63, 0.22)'
                c.lineWidth = 3
                circle(c, x, y, radius)
                return c.stroke()
            }

            const pulse = 0.5 + 0.5 * Math.sin(now / 260 + pad)
            c.fillStyle = `rgba(255, 210, 63, ${0.1 + 0.08 * pulse})`
            circle(c, x, y, radius + 12 + 4 * pulse)
            c.fill()
            c.fillStyle = COLORS.boost
            circle(c, x, y, radius)
            c.fill()
        })
    }

    /** A fast ball leaves a streak behind it. */
    private drawTrail(scene: Scene, pitch: Pitch, now: number) {
        const c = this.context
        const { x, y, vx, vy } = scene.ball
        this.trail.push({ x, y, at: now, speed: Math.hypot(vx, vy) })
        while (this.trail.length && now - this.trail[0].at > 220) this.trail.shift()

        for (const spot of this.trail) {
            const age = (now - spot.at) / 220
            const strength = Math.min(Math.max((spot.speed - 450) / 700, 0), 1)
            if (strength === 0) continue
            c.fillStyle = `rgba(244, 237, 228, ${0.16 * strength * (1 - age)})`
            circle(c, spot.x, spot.y, pitch.ballRadius * (1 - age * 0.5))
            c.fill()
        }
    }

    private drawBall(scene: Scene, pitch: Pitch) {
        const c = this.context
        const { x, y } = scene.ball
        const radius = pitch.ballRadius

        c.fillStyle = 'rgba(0, 0, 0, 0.3)'
        circle(c, x + 4, y + 5, radius)
        c.fill()
        c.fillStyle = COLORS.ball
        c.strokeStyle = COLORS.ink
        c.lineWidth = 3
        circle(c, x, y, radius)
        c.fill()
        c.stroke()

        // Its markings turn as it rolls.
        c.save()
        c.translate(x, y)
        circle(c, 0, 0, radius - 2)
        c.clip()
        c.fillStyle = COLORS.ink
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
        const c = this.context
        const team = TEAMS[car.team]
        const [half, radius] = [pitch.carHalf + pitch.carRadius, pitch.carRadius]

        c.save()
        c.translate(car.x, car.y)
        if (car.isMe) {
            c.strokeStyle = 'rgba(255, 255, 255, 0.85)'
            c.lineWidth = 3
            circle(c, 0, 0, half + 12)
            c.stroke()
        }
        c.rotate(car.heading)

        if (car.isBoosting) {
            const flame = 26 + 12 * Math.sin(now / 28 + car.seat * 2)
            c.fillStyle = 'rgba(255, 138, 30, 0.9)'
            c.beginPath()
            c.moveTo(-half + 4, -radius * 0.6)
            c.lineTo(-half - flame, 0)
            c.lineTo(-half + 4, radius * 0.6)
            c.fill()
            c.fillStyle = COLORS.boost
            c.beginPath()
            c.moveTo(-half + 4, -radius * 0.3)
            c.lineTo(-half - flame * 0.55, 0)
            c.lineTo(-half + 4, radius * 0.3)
            c.fill()
        }

        c.fillStyle = COLORS.ink
        for (const [x, y] of [[-19, -radius - 2], [-19, radius - 4], [15, -radius - 2], [15, radius - 4]]) {
            c.beginPath()
            c.roundRect(x - 6, y, 14, 6, 2)
            c.fill()
        }

        c.fillStyle = team.color
        c.strokeStyle = COLORS.ink
        c.lineWidth = 2.5
        c.beginPath()
        c.roundRect(-half, -radius, half * 2, radius * 2, [9, 14, 14, 9])
        c.fill()
        c.stroke()

        // A darker hood, the windshield, and a stripe down the viewer's own car.
        c.fillStyle = team.dark
        c.beginPath()
        c.roundRect(half - 16, -radius + 4, 12, radius * 2 - 8, 5)
        c.fill()
        c.fillStyle = 'rgba(22, 22, 29, 0.82)'
        c.beginPath()
        c.roundRect(-2, -radius + 5, 15, radius * 2 - 10, 5)
        c.fill()
        if (car.isMe) {
            c.fillStyle = 'rgba(255, 255, 255, 0.9)'
            c.fillRect(-half + 4, -3, half - 8, 6)
        }
        c.restore()
    }

    /** Names are drawn on the screen, not on the pitch, so they stay the right way up. */
    private drawName(car: Drawn, pitch: Pitch, scale: number) {
        const c = this.context
        const at = this.project(car.x, car.y)
        const size = car.isMe ? 13 : 12

        c.font = `${car.isMe ? 800 : 600} ${size}px ${FONT}`
        c.textAlign = 'center'
        c.textBaseline = 'alphabetic'
        c.lineJoin = 'round'
        c.lineWidth = 3
        c.strokeStyle = 'rgba(8, 8, 12, 0.85)'
        c.fillStyle = car.isMe ? '#fff' : TEAMS[car.team].color
        const y = at.y - (pitch.carHalf + pitch.carRadius + (car.isMe ? 14 : 4)) * scale - 5
        c.strokeText(car.isMe ? 'You' : car.name, at.x, y)
        c.fillText(car.isMe ? 'You' : car.name, at.x, y)
    }

    private drawEffect(effect: Effect, pitch: Pitch, now: number) {
        const c = this.context
        const age = now - effect.at

        if (effect.kind === 'spark') {
            const t = age / 320
            if (t >= 1) return
            c.strokeStyle = `rgba(255, 255, 255, ${0.7 * (1 - t)})`
            c.lineWidth = 4 * (1 - t)
            circle(c, effect.x, effect.y, pitch.ballRadius + 46 * t)
            return c.stroke()
        }

        // A goal bursts out of the net, back into the pitch.
        const t = age / 1500
        if (t >= 1) return
        const inward = effect.x === 0 ? 0 : Math.PI
        for (let i = 0; i < 44; i++) {
            const direction = inward + (((i * 0.618) % 1) - 0.5) * 2.6
            const travel = (220 + ((i * 97) % 420)) * (1 - (1 - t) ** 2)
            c.fillStyle = i % 3 === 0 ? '#fff' : TEAMS[effect.team].color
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
        c.fillStyle = COLORS.ball
        c.strokeStyle = COLORS.ink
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
        c.fillStyle = 'rgba(255, 255, 255, 0.07)'
        c.strokeStyle = 'rgba(255, 255, 255, 0.28)'
        c.lineWidth = 2
        circle(c, origin.x, origin.y, STICK_RADIUS + 14)
        c.fill()
        c.stroke()
        c.fillStyle = 'rgba(255, 255, 255, 0.5)'
        circle(c, origin.x + x * STICK_RADIUS, origin.y + y * STICK_RADIUS, 26)
        c.fill()
    }
}
