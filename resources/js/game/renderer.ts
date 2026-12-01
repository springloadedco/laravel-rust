import { Palette } from '../exhibits/palette'
import { STICK_RADIUS } from '../input/stick'
import { Controls } from './controls'
import { Drawn, Game } from './game'
import { CRAB, DASHING, FROZEN, SHIELDED } from './protocol'

// The Laravel logo's outline, from Simple Icons, on a 24 × 24 grid.
const LOGO = new Path2D(
    'M23.642 5.43a.364.364 0 01.014.1v5.149c0 .135-.073.26-.189.326l-4.323 2.49v4.934a.378.378 0 01-.188.326L9.93 23.949a.316.316 0 01-.066.027c-.008.002-.016.008-.024.01a.348.348 0 01-.192 0c-.011-.002-.02-.008-.03-.012-.02-.008-.042-.014-.062-.025L.533 18.755a.376.376 0 01-.189-.326V2.974c0-.033.005-.066.014-.098.003-.012.01-.02.014-.032a.369.369 0 01.023-.058c.004-.013.015-.022.023-.033l.033-.045c.012-.01.025-.018.037-.027.014-.012.027-.024.041-.034H.53L5.043.05a.375.375 0 01.375 0L9.93 2.647h.002c.015.01.027.021.04.033l.038.027c.013.014.02.03.033.045.008.011.02.021.025.033.01.02.017.038.024.058.003.011.01.021.013.032.01.031.014.064.014.098v9.652l3.76-2.164V5.527c0-.033.004-.066.013-.098.003-.01.01-.02.013-.032a.487.487 0 01.024-.059c.007-.012.018-.02.025-.033.012-.015.021-.03.033-.043.012-.012.025-.02.037-.028.014-.01.026-.023.041-.032h.001l4.513-2.598a.375.375 0 01.375 0l4.513 2.598c.016.01.027.021.042.031.012.01.025.018.036.028.013.014.022.03.034.044.008.012.019.021.024.033.011.02.018.04.024.06.006.01.012.021.015.032zm-.74 5.032V6.179l-1.578.908-2.182 1.256v4.283zm-4.51 7.75v-4.287l-2.147 1.225-6.126 3.498v4.325zM1.093 3.624v14.588l8.273 4.761v-4.325l-4.322-2.445-.002-.003H5.04c-.014-.01-.025-.021-.04-.031-.011-.01-.024-.018-.035-.027l-.001-.002c-.013-.012-.021-.025-.031-.039-.01-.012-.021-.023-.028-.037v-.002c-.008-.014-.013-.031-.02-.047-.006-.016-.014-.027-.018-.043a.49.49 0 01-.008-.057c-.002-.014-.006-.027-.006-.041V5.789l-2.18-1.257zM5.23.81L1.47 2.974l3.76 2.164 3.758-2.164zm1.956 13.505l2.182-1.256V3.624l-1.58.91-2.182 1.255v9.435zm11.581-10.95l-3.76 2.163 3.76 2.163 3.759-2.164zm-.376 4.978L16.21 7.087 14.63 6.18v4.283l2.182 1.256 1.58.908zm-8.65 9.654l5.514-3.148 2.756-1.572-3.757-2.163-4.323 2.489-3.941 2.27z',
)

/** What the page's stylesheet sets for the canvas, for light and for dark: game.css. */
const PAINT = [
    'outside',
    'floor',
    'grid',
    'mark',
    'wall',
    'ink',
    'ink-soft',
    'me',
    'pillar-1',
    'pillar-2',
    'pillar-3',
    'pillar-4',
] as const

type Paint = Record<(typeof PAINT)[number], string>

/**
 * The crabs' and the artisans' own colours, the same on light and dark. The artisans are elephants,
 * PHP's animal, in the brand's Tech Gray with Blossom ears, and the crabs are Rust's.
 */
const SPRITE = {
    elephant: '#b1bac0',
    ear: '#fbd9c9',
    beanie: '#ff2d20',
    crab: '#f4581c',
    crabDark: '#b23a0b',
    ink: '#231f20',
}

/** The view shows about this many square arena units, whatever the screen's shape. */
const VIEW_AREA = 1300 * 800
/** The view never shows more than this, which is as far as the server's snapshots reach. */
const MAX_VIEW = { width: 1900, height: 1560 }
/** How far past the arena's walls the camera may show. */
const OVERSCAN = 110
const LABEL_SIZE = 12.5
const FONT = "Satoshi, 'Satoshi Fallback: Arial', Arial, sans-serif"

export class Renderer {
    private context: CanvasRenderingContext2D
    private palette: Palette<(typeof PAINT)[number]>
    private paint = {} as Paint
    private camera = { x: 0, y: 0, isPlaced: false }
    /** The last way each player moved, so a player who stops keeps looking that way. */
    private facing = new Map<number, { x: number; y: number }>()
    private isCalm = matchMedia('(prefers-reduced-motion: reduce)').matches

    constructor(
        private canvas: HTMLCanvasElement,
        private game: Game,
        private controls: Controls,
    ) {
        this.context = canvas.getContext('2d')!
        this.palette = new Palette(canvas, PAINT)
    }

    draw(now: number, dt: number) {
        const { canvas, context, game } = this
        const paint = (this.paint = this.palette.at(now))
        const ratio = Math.min(window.devicePixelRatio || 1, 2.5)
        const [width, height] = [canvas.clientWidth, canvas.clientHeight]
        if (canvas.width !== Math.round(width * ratio) || canvas.height !== Math.round(height * ratio)) {
            canvas.width = Math.round(width * ratio)
            canvas.height = Math.round(height * ratio)
        }

        const scene = game.scene(now)
        const arena = game.arena
        const radius = game.rules?.radius ?? 22
        const scale = Math.max(
            Math.min(Math.max(Math.sqrt((width * height) / VIEW_AREA), 0.62), 1.5),
            width / MAX_VIEW.width,
            height / MAX_VIEW.height,
        )

        // Follow the focus, without showing much past the walls...
        const target = scene.focus ?? { x: arena.width / 2, y: arena.height / 2 }
        const follow = this.camera.isPlaced ? 1 - Math.exp(-dt * (game.me === null ? 4 : 16)) : 1
        const bound = (center: number, view: number, size: number) =>
            view >= size + OVERSCAN * 2
                ? size / 2
                : Math.min(Math.max(center, view / 2 - OVERSCAN), size - view / 2 + OVERSCAN)
        const aim = {
            x: bound(target.x, width / scale, arena.width),
            y: bound(target.y, height / scale, arena.height),
        }
        if (Math.hypot(aim.x - this.camera.x, aim.y - this.camera.y) > 900) this.camera.isPlaced = false
        this.camera.x += (aim.x - this.camera.x) * (this.camera.isPlaced ? follow : 1)
        this.camera.y += (aim.y - this.camera.y) * (this.camera.isPlaced ? follow : 1)
        this.camera.isPlaced = true

        const sincePinched = now - game.pinchedAt
        const shake = !this.isCalm && sincePinched < 400 ? (1 - sincePinched / 400) * 9 : 0
        const toScreen = (x: number, y: number) => ({
            x: (x - this.camera.x) * scale + width / 2,
            y: (y - this.camera.y) * scale + height / 2,
        })

        context.setTransform(ratio, 0, 0, ratio, 0, 0)
        context.fillStyle = paint.outside
        context.fillRect(0, 0, width, height)

        context.save()
        context.translate(width / 2 + (Math.random() - 0.5) * shake, height / 2 + (Math.random() - 0.5) * shake)
        context.scale(scale, scale)
        context.translate(-this.camera.x, -this.camera.y)

        this.drawArena(width / scale, height / scale)

        scene.players.sort((a, b) => a.y - b.y)
        for (const player of scene.players) this.drawPlayer(player, radius, scale, now)
        this.drawEffects(now, scale)
        context.restore()

        const me = scene.focus?.isMe ? scene.focus : null
        if (me) {
            this.controls.anchor = toScreen(me.x, me.y)
            this.drawHint(me, toScreen, width, height, now)
        }
        this.drawStick()

        if (sincePinched < 700) {
            context.fillStyle = SPRITE.crab
            context.globalAlpha = (1 - sincePinched / 700) * 0.4
            context.fillRect(0, 0, width, height)
            context.globalAlpha = 1
        }

        if (this.facing.size > 400) this.facing.clear()
    }

    private drawArena(viewWidth: number, viewHeight: number) {
        const { context: c, camera, paint } = this
        const arena = this.game.arena

        c.fillStyle = paint.floor
        c.fillRect(0, 0, arena.width, arena.height)

        // Only the tile lines in view...
        const spacing = 120
        const [left, right] = [Math.max(0, camera.x - viewWidth / 2), Math.min(arena.width, camera.x + viewWidth / 2)]
        const [top, bottom] = [Math.max(0, camera.y - viewHeight / 2), Math.min(arena.height, camera.y + viewHeight / 2)]
        c.strokeStyle = paint.grid
        c.lineWidth = 2
        c.beginPath()
        for (let x = Math.ceil(left / spacing) * spacing; x <= right; x += spacing) {
            c.moveTo(x, top)
            c.lineTo(x, bottom)
        }
        for (let y = Math.ceil(top / spacing) * spacing; y <= bottom; y += spacing) {
            c.moveTo(left, y)
            c.lineTo(right, y)
        }
        c.stroke()

        const logo = Math.min(arena.width, arena.height) * 0.5
        c.save()
        c.translate(arena.width / 2 - logo / 2, arena.height / 2 - logo / 2)
        c.scale(logo / 24, logo / 24)
        c.fillStyle = paint.mark
        c.fill(LOGO)
        c.restore()

        c.strokeStyle = paint.wall
        c.lineWidth = 6
        c.strokeRect(-3, -3, arena.width + 6, arena.height + 6)

        // The pillars are flat discs in the brand's colours, one after another.
        const discs = [paint['pillar-1'], paint['pillar-2'], paint['pillar-3'], paint['pillar-4']]
        c.strokeStyle = paint.wall
        c.lineWidth = 4
        arena.pillars.forEach(([x, y, r], pillar) => {
            if (Math.abs(x - camera.x) > viewWidth / 2 + r || Math.abs(y - camera.y) > viewHeight / 2 + r) return
            c.fillStyle = discs[pillar % discs.length]
            circle(c, x, y, r)
            c.fill()
            c.stroke()
        })
    }

    private drawPlayer(player: Drawn, r: number, scale: number, now: number) {
        const { context: c, paint } = this
        const isCrab = (player.flags & CRAB) !== 0
        const isFrozen = (player.flags & FROZEN) !== 0
        const pace = Math.hypot(player.vx, player.vy)

        let facing = this.facing.get(player.id)
        if (!facing) this.facing.set(player.id, (facing = { x: 0, y: 1 }))
        if (pace > 25) [facing.x, facing.y] = [player.vx / pace, player.vy / pace]

        if (player.flags & DASHING && pace > 1) {
            c.fillStyle = isCrab ? SPRITE.crab : paint['ink-soft']
            for (let ghost = 3; ghost >= 1; ghost--) {
                c.globalAlpha = 0.22 - ghost * 0.05
                circle(c, player.x - (player.vx / pace) * ghost * 16, player.y - (player.vy / pace) * ghost * 16, r * 0.9)
                c.fill()
            }
            c.globalAlpha = 1
        }

        c.save()
        c.translate(player.x, player.y)

        // The viewer stands on a disc of Energy, and everyone else on their shadow.
        if (player.isMe) {
            c.fillStyle = paint.me
            c.strokeStyle = SPRITE.ink
            c.lineWidth = 2.5 / scale
            ellipse(c, 0, r * 0.78, r * 1.55, r * 0.66)
            c.fill()
            c.stroke()
        } else {
            c.globalAlpha = 0.14
            c.fillStyle = paint.ink
            ellipse(c, 0, r * 0.82, r * 0.95, r * 0.32)
            c.fill()
            c.globalAlpha = 1
        }

        // Someone hatching or turning into a crab shivers and blinks...
        if (isFrozen) {
            c.translate(Math.sin(now / 28 + player.id) * 1.6, 0)
            c.globalAlpha = 0.55 + 0.35 * Math.sin(now / 90)
        }
        if (isCrab) drawCrab(c, r, now, player.id, pace > 25 && !isFrozen, facing)
        else drawArtisan(c, r, now, player.id, pace > 25, facing)
        c.globalAlpha = 1

        if (player.flags & SHIELDED) {
            c.strokeStyle = paint.ink
            c.lineWidth = 2.5
            c.setLineDash([7, 6])
            circle(c, 0, 0, r + 9)
            c.stroke()
            c.setLineDash([])
        }

        const person = this.game.people.get(player.id)
        const size = LABEL_SIZE / scale
        c.font = `${player.isMe ? 700 : 500} ${size}px ${FONT}`
        c.textAlign = 'center'
        c.textBaseline = 'top'
        c.lineJoin = 'round'
        c.lineWidth = 3.5 / scale
        c.strokeStyle = paint.floor
        c.fillStyle = person?.isBot && !player.isMe ? paint['ink-soft'] : paint.ink
        const label = player.isMe ? 'You' : (person?.name ?? '')
        // The viewer's name goes under their disc.
        const below = r * (player.isMe ? 1.62 : 1.22)
        c.strokeText(label, 0, below)
        c.fillText(label, 0, below)
        c.restore()
    }

    private drawEffects(now: number, scale: number) {
        const { context: c, paint } = this

        for (const effect of this.game.effects) {
            const age = (now - effect.at) / 1000
            if (age > 1) continue

            if (effect.kind === 'text') {
                c.globalAlpha = 1 - age
                c.font = `900 ${22 / scale}px ${FONT}`
                c.textAlign = 'center'
                c.textBaseline = 'middle'
                c.lineWidth = 4 / scale
                c.strokeStyle = paint.floor
                c.fillStyle = paint.ink
                c.strokeText(effect.text!, effect.x, effect.y - 40 - age * 50)
                c.fillText(effect.text!, effect.x, effect.y - 40 - age * 50)
                c.globalAlpha = 1
                continue
            }

            if (age > 0.6) continue
            const spread = 1 - (1 - age / 0.6) ** 2
            c.globalAlpha = 1 - age / 0.6
            c.strokeStyle = SPRITE.crab
            c.lineWidth = 5
            circle(c, effect.x, effect.y, 24 + spread * 46)
            c.stroke()
            c.fillStyle = paint.ink
            for (let spark = 0; spark < 10; spark++) {
                const angle = (spark / 10) * Math.PI * 2 + effect.at
                circle(c, effect.x + Math.cos(angle) * (20 + spread * 70), effect.y + Math.sin(angle) * (20 + spread * 70), 5 * (1 - age / 0.6))
                c.fill()
            }
            c.globalAlpha = 1
        }
    }

    /** An arrow at the screen's edge toward the nearest player of the other side, when they are out of view. */
    private drawHint(
        me: Drawn,
        toScreen: (x: number, y: number) => { x: number; y: number },
        width: number,
        height: number,
        now: number,
    ) {
        const nearest = this.game.nearest()
        if (!nearest || !this.game.round.running) return

        const [from, to] = [toScreen(me.x, me.y), toScreen(nearest.x, nearest.y)]
        const margin = 34
        if (to.x > margin && to.x < width - margin && to.y > margin && to.y < height - margin) return

        // Walk from the player toward them until the edge of the screen...
        const [dx, dy] = [to.x - from.x, to.y - from.y]
        const reachX = dx > 0 ? (width - margin - from.x) / dx : dx < 0 ? (margin - from.x) / dx : Infinity
        const reachY = dy > 0 ? (height - margin - from.y) / dy : dy < 0 ? (margin - from.y) / dy : Infinity
        const reach = Math.max(0, Math.min(reachX, reachY, 1))
        const isCrab = (me.flags & CRAB) !== 0

        const c = this.context
        c.save()
        c.translate(from.x + dx * reach, from.y + dy * reach)
        c.rotate(Math.atan2(dy, dx))
        c.globalAlpha = 0.65 + 0.3 * Math.sin(now / 160)
        c.fillStyle = isCrab ? this.paint.ink : SPRITE.crab
        c.beginPath()
        c.moveTo(14, 0)
        c.lineTo(-8, -11)
        c.lineTo(-3, 0)
        c.lineTo(-8, 11)
        c.closePath()
        c.fill()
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

type Facing = { x: number; y: number }

/** An artisan: an elephant's face in a Laravel-red beanie, whose eyes and trunk follow the way it's going. */
function drawArtisan(c: CanvasRenderingContext2D, r: number, now: number, id: number, isMoving: boolean, facing: Facing) {
    // A little bounce in the step, and the ears flap with it...
    const step = isMoving ? Math.sin(now / 90 + id) : 0
    c.translate(0, -Math.abs(step) * r * 0.08)

    c.lineCap = 'round'
    c.lineJoin = 'round'
    c.strokeStyle = SPRITE.ink
    c.lineWidth = r * 0.09

    for (const side of [-1, 1]) {
        const flap = 1 + step * side * 0.07
        c.fillStyle = SPRITE.elephant
        ellipse(c, side * r * 0.9, -r * 0.08, r * 0.56 * flap, r * 0.74)
        c.fill()
        c.stroke()
        c.fillStyle = SPRITE.ear
        ellipse(c, side * r * 0.98, -r * 0.06, r * 0.3 * flap, r * 0.46)
        c.fill()
    }

    c.fillStyle = SPRITE.elephant
    circle(c, 0, 0, r * 0.9)
    c.fill()
    c.stroke()

    // The trunk hangs from between the eyes: its outline first, then its fill, which joins the face.
    const tip = { x: facing.x * r * 0.42 + step * r * 0.06, y: r * 1.02 }
    for (const [color, width, from] of [[SPRITE.ink, 0.44, 0.5], [SPRITE.elephant, 0.27, 0.24]] as const) {
        c.strokeStyle = color
        c.lineWidth = r * width
        c.beginPath()
        c.moveTo(0, r * from)
        c.quadraticCurveTo(0, r * 0.86, tip.x, tip.y)
        c.stroke()
    }

    c.fillStyle = SPRITE.beanie
    c.strokeStyle = SPRITE.ink
    c.lineWidth = r * 0.09
    c.beginPath()
    c.arc(0, 0, r * 0.9, Math.PI * 1.17, Math.PI * 1.83)
    c.closePath()
    c.fill()
    c.stroke()
    circle(c, 0, -r * 0.94, r * 0.17)
    c.fill()
    c.stroke()

    c.fillStyle = SPRITE.ink
    for (const side of [-1, 1]) {
        ellipse(c, side * r * 0.36 + facing.x * r * 0.14, -r * 0.06 + facing.y * r * 0.1, r * 0.1, r * 0.15)
        c.fill()
    }
}

function drawCrab(c: CanvasRenderingContext2D, r: number, now: number, id: number, isMoving: boolean, facing: Facing) {
    const step = isMoving ? Math.sin(now / 55 + id) : 0

    c.lineCap = 'round'
    c.strokeStyle = SPRITE.crabDark
    c.lineWidth = r * 0.16
    c.beginPath()
    for (const side of [-1, 1]) {
        for (let leg = 0; leg < 3; leg++) {
            const lift = (leg % 2 === 0 ? step : -step) * r * 0.14
            const y = r * (0.2 + leg * 0.24)
            c.moveTo(side * r * 0.7, y)
            c.lineTo(side * r * 1.3, y + r * 0.22 + lift)
        }
    }
    c.stroke()

    // Each claw opens and shuts...
    for (const side of [-1, 1]) {
        const [x, y] = [side * r * 1.1, -r * 0.6]
        c.strokeStyle = SPRITE.crabDark
        c.lineWidth = r * 0.2
        c.beginPath()
        c.moveTo(side * r * 0.75, -r * 0.15)
        c.lineTo(x, y)
        c.stroke()

        const open = 0.3 + 0.28 * (0.5 + 0.5 * Math.sin(now / 130 + id + side))
        const aim = -Math.PI / 2 + side * 0.45
        c.fillStyle = SPRITE.crab
        c.strokeStyle = SPRITE.crabDark
        c.lineWidth = r * 0.08
        c.beginPath()
        c.moveTo(x, y)
        c.arc(x, y, r * 0.44, aim + open, aim - open + Math.PI * 2)
        c.closePath()
        c.fill()
        c.stroke()
    }

    c.fillStyle = SPRITE.crab
    c.strokeStyle = SPRITE.crabDark
    c.lineWidth = r * 0.09
    ellipse(c, 0, r * 0.1, r * 1.05, r * 0.82)
    c.fill()
    c.stroke()

    for (const side of [-1, 1]) {
        const [x, y] = [side * r * 0.34, -r * 0.92]
        c.strokeStyle = SPRITE.crabDark
        c.lineWidth = r * 0.13
        c.beginPath()
        c.moveTo(side * r * 0.3, -r * 0.5)
        c.lineTo(x, y)
        c.stroke()
        c.fillStyle = '#fff'
        circle(c, x, y, r * 0.21)
        c.fill()
        c.fillStyle = SPRITE.ink
        circle(c, x + facing.x * r * 0.08, y + facing.y * r * 0.08, r * 0.11)
        c.fill()
    }

    c.strokeStyle = SPRITE.crabDark
    c.lineWidth = r * 0.09
    c.beginPath()
    c.arc(0, r * 0.15, r * 0.3, Math.PI * 0.2, Math.PI * 0.8)
    c.stroke()
}

function circle(c: CanvasRenderingContext2D, x: number, y: number, r: number) {
    c.beginPath()
    c.arc(x, y, Math.max(r, 0), 0, Math.PI * 2)
}

function ellipse(c: CanvasRenderingContext2D, x: number, y: number, rx: number, ry: number) {
    c.beginPath()
    c.ellipse(x, y, rx, ry, 0, 0, Math.PI * 2)
}
