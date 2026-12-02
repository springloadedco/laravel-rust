import { Palette } from '../exhibits/palette'
import { Camera, Vec3 } from './camera'
import { Sim } from './sim'

/** What each kind of cell looks like, by its number in craft/src/lib.rs. The floor's colours come from the page. */
export const KINDS = [
    { kind: 1, name: 'Charcoal', color: '#231f20' },
    { kind: 2, name: 'Slate', color: '#373d42' },
    { kind: 3, name: 'Gray', color: '#b1bac0' },
    { kind: 4, name: 'White', color: '#ffffff' },
    { kind: 5, name: 'Blossom', color: '#fee7dc' },
    { kind: 6, name: 'Energy', color: '#fff200' },
    { kind: 7, name: 'Red', color: '#ff2d20' },
    { kind: 8, name: 'Sand', color: '#e6c27a' },
    { kind: 9, name: 'Water', color: '#2f7fe0' },
] as const
const FLOOR = 10
const LOGO = 11
const SPRINGLOADED = 12
const LARAVEL_RED = '#ff2d20'

const PAINT = ['sky', 'floor', 'floor-line', 'springloaded'] as const

/** Draws the world by following a ray from the camera through each pixel, cell by cell, in a WebGL shader. */
export class Renderer {
    private gl: WebGL2RenderingContext
    private program: WebGLProgram
    private texture: WebGLTexture
    private uniforms: Record<string, WebGLUniformLocation | null> = {}
    private palette: Palette<(typeof PAINT)[number]>
    private colors = new Float32Array(13 * 3)
    /** How many pixels the canvas has for each CSS pixel, which drops when frames are slow. */
    private scale: number
    private slow = 0
    private frames = 0

    cursor: { cell: Vec3; normal: Vec3; isErasing: boolean } | null = null

    constructor(
        private canvas: HTMLCanvasElement,
        private sim: Sim,
        private camera: Camera,
    ) {
        const gl = canvas.getContext('webgl2', { antialias: false, alpha: false })
        if (!gl) throw new Error('WebGL 2 is not available.')
        this.gl = gl
        this.scale = Math.min(window.devicePixelRatio || 1, 1.5)
        this.palette = new Palette(canvas, PAINT)

        this.program = link(gl, VERTEX, FRAGMENT)
        for (const name of ['cells', 'size', 'eye', 'forward', 'right', 'up', 'lens', 'colors', 'sky', 'cursor', 'cursorNormal', 'cursorMode', 'time']) {
            this.uniforms[name] = gl.getUniformLocation(this.program, name)
        }

        this.texture = gl.createTexture()!
        gl.bindTexture(gl.TEXTURE_3D, this.texture)
        gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MIN_FILTER, gl.NEAREST)
        gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MAG_FILTER, gl.NEAREST)
        // Stored as x, then z, then y, the same order as the cells, so a chunk uploads straight from them...
        gl.texStorage3D(gl.TEXTURE_3D, 1, gl.R8UI, sim.width, sim.depth, sim.height)

        for (const { kind, color } of KINDS) this.colors.set(rgb(color), kind * 3)
        this.colors.set(rgb(LARAVEL_RED), LOGO * 3)
    }

    /** Send the chunks that changed since the last frame to the GPU. */
    upload() {
        const { gl, sim } = this
        const dirty = sim.dirty()
        const chunk = sim.chunk
        const [across, deep] = [sim.width / chunk, sim.depth / chunk]
        const changed: number[] = []
        dirty.forEach((mark, at) => mark && changed.push(at))
        if (changed.length === 0) return

        const cells = sim.cells()
        gl.bindTexture(gl.TEXTURE_3D, this.texture)
        gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1)
        gl.pixelStorei(gl.UNPACK_ROW_LENGTH, sim.width)
        gl.pixelStorei(gl.UNPACK_IMAGE_HEIGHT, sim.depth)

        if (changed.length > dirty.length / 4) {
            this.skip(0, 0, 0)
            gl.texSubImage3D(gl.TEXTURE_3D, 0, 0, 0, 0, sim.width, sim.depth, sim.height, gl.RED_INTEGER, gl.UNSIGNED_BYTE, cells)
        } else {
            for (const at of changed) {
                const [x, z, y] = [(at % across) * chunk, (Math.floor(at / across) % deep) * chunk, Math.floor(at / (across * deep)) * chunk]
                this.skip(x, z, y)
                gl.texSubImage3D(gl.TEXTURE_3D, 0, x, z, y, chunk, chunk, chunk, gl.RED_INTEGER, gl.UNSIGNED_BYTE, cells)
            }
        }
        this.skip(0, 0, 0)
        sim.drawn()
    }

    private skip(x: number, z: number, y: number) {
        this.gl.pixelStorei(this.gl.UNPACK_SKIP_PIXELS, x)
        this.gl.pixelStorei(this.gl.UNPACK_SKIP_ROWS, z)
        this.gl.pixelStorei(this.gl.UNPACK_SKIP_IMAGES, y)
    }

    draw(now: number, frameMillis: number) {
        const { gl, canvas, camera, sim } = this
        this.adapt(frameMillis)

        const width = Math.max(1, Math.round(canvas.clientWidth * this.scale))
        const height = Math.max(1, Math.round(canvas.clientHeight * this.scale))
        if (canvas.width !== width || canvas.height !== height) {
            canvas.width = width
            canvas.height = height
        }

        camera.aspect = width / height
        const paint = this.palette.at(now)
        this.colors.set(rgb(paint.floor), FLOOR * 3)
        this.colors.set(rgb(paint.springloaded), SPRINGLOADED * 3)
        const { eye, forward, right, up, tan } = camera.basis()
        const u = this.uniforms

        gl.viewport(0, 0, width, height)
        gl.useProgram(this.program)
        gl.activeTexture(gl.TEXTURE0)
        gl.bindTexture(gl.TEXTURE_3D, this.texture)
        gl.uniform1i(u.cells, 0)
        gl.uniform3f(u.size, sim.width, sim.height, sim.depth)
        gl.uniform3fv(u.eye, eye)
        gl.uniform3fv(u.forward, forward)
        gl.uniform3fv(u.right, right)
        gl.uniform3fv(u.up, up)
        gl.uniform2f(u.lens, tan * (width / height), tan)
        gl.uniform3fv(u.colors, this.colors)
        gl.uniform3fv(u.sky, [...rgb(paint.sky), ...rgb(paint['floor-line'])])
        gl.uniform3iv(u.cursor, this.cursor?.cell ?? [-1, -1, -1])
        gl.uniform3iv(u.cursorNormal, this.cursor?.normal ?? [0, 0, 0])
        gl.uniform1i(u.cursorMode, this.cursor ? (this.cursor.isErasing ? 2 : 1) : 0)
        gl.uniform1f(u.time, (now / 1000) % 1000)
        gl.drawArrays(gl.TRIANGLES, 0, 3)
    }

    /**
     * Draw fewer pixels while frames take longer than about 40 a second allows, and more again
     * when they don't. A frame far too slow, as on a weak GPU, drops them at once.
     */
    private adapt(frameMillis: number) {
        if (frameMillis > 60 && this.scale > 0.25) {
            this.scale = Math.max(0.25, this.scale * 0.7)
            this.frames = this.slow = 0
            return
        }
        this.frames++
        if (frameMillis > 25) this.slow++
        if (this.frames < 60) return

        const best = Math.min(window.devicePixelRatio || 1, 1.5)
        if (this.slow > 30) this.scale = Math.max(0.25, this.scale * 0.8)
        else if (this.slow < 3) this.scale = Math.min(best, this.scale * 1.1)
        this.frames = 0
        this.slow = 0
    }
}

/** A colour as the page writes it, as red, green and blue from 0 to 1. */
const parsed = new Map<string, Vec3>()
function rgb(color: string): Vec3 {
    let found = parsed.get(color)
    if (!found) {
        const context = document.createElement('canvas').getContext('2d')!
        context.fillStyle = color
        const hex = context.fillStyle as string
        found = hex.startsWith('#')
            ? [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16) / 255) as Vec3
            : ((hex.match(/[\d.]+/g) ?? ['0', '0', '0']).slice(0, 3).map((part) => Number(part) / 255) as Vec3)
        parsed.set(color, found)
    }

    return found
}

function link(gl: WebGL2RenderingContext, vertex: string, fragment: string) {
    const program = gl.createProgram()!
    for (const [type, source] of [
        [gl.VERTEX_SHADER, vertex],
        [gl.FRAGMENT_SHADER, fragment],
    ] as const) {
        const shader = gl.createShader(type)!
        gl.shaderSource(shader, source)
        gl.compileShader(shader)
        if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(shader) ?? 'shader')
        gl.attachShader(program, shader)
    }
    gl.linkProgram(program)
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program) ?? 'program')

    return program
}

/** One triangle that covers the screen. */
const VERTEX = `#version 300 es
out vec2 screen;
void main() {
    vec2 corner = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    screen = corner * 2.0 - 1.0;
    gl_Position = vec4(screen, 0.0, 1.0);
}`

const FRAGMENT = `#version 300 es
precision highp float;
precision highp int;
precision highp usampler3D;

uniform usampler3D cells;
uniform vec3 size;
uniform vec3 eye, forward, right, up;
uniform vec2 lens;
uniform vec3 colors[13];
uniform vec3 sky[2];
uniform ivec3 cursor, cursorNormal;
uniform int cursorMode;
uniform float time;

in vec2 screen;
out vec4 color;

const uint EMPTY = 0u;
const uint SAND = 8u;
const uint WATER = 9u;
const uint FLOOR = 10u;
const vec3 SUN = normalize(vec3(0.45, 1.0, 0.3));

uint at(ivec3 p) {
    return texelFetch(cells, ivec3(p.x, p.z, p.y), 0).r;
}

// Where a ray enters and leaves the world's box, or nothing if it misses.
vec2 box(vec3 origin, vec3 direction) {
    vec3 inverse = 1.0 / direction;
    vec3 a = -origin * inverse;
    vec3 b = (size - origin) * inverse;
    vec3 low = min(a, b), high = max(a, b);
    return vec2(max(max(low.x, low.y), max(low.z, 0.0)), min(min(high.x, high.y), high.z));
}

float grain(ivec3 p) {
    uint h = uint(p.x) * 73856093u ^ uint(p.y) * 19349663u ^ uint(p.z) * 83492791u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    return float(h & 255u) / 255.0;
}

// Whether anything solid lies between a point and the sun.
bool shaded(vec3 origin) {
    vec3 direction = SUN;
    vec2 span = box(origin, direction);
    ivec3 cell = ivec3(floor(origin));
    vec3 stepping = sign(direction);
    vec3 delta = abs(1.0 / direction);
    vec3 next = (vec3(cell) + max(stepping, 0.0) - origin) / direction;
    for (int i = 0; i < 96; i++) {
        float t = min(min(next.x, next.y), next.z);
        if (t > span.y) return false;
        if (next.x <= next.y && next.x <= next.z) { cell.x += int(stepping.x); next.x += delta.x; }
        else if (next.y <= next.z) { cell.y += int(stepping.y); next.y += delta.y; }
        else { cell.z += int(stepping.z); next.z += delta.z; }
        uint kind = at(cell);
        if (kind != EMPTY && kind != WATER) return true;
    }
    return false;
}

void main() {
    vec3 direction = normalize(forward + screen.x * lens.x * right + screen.y * lens.y * up);
    vec3 background = mix(sky[0], sky[0] * 0.94, clamp(-direction.y * 2.0 + 0.4, 0.0, 1.0));
    vec2 span = box(eye, direction);
    if (span.x > span.y) { color = vec4(background, 1.0); return; }

    vec3 origin = eye + direction * (span.x + 1e-3);
    ivec3 cell = clamp(ivec3(floor(origin)), ivec3(0), ivec3(size) - 1);
    vec3 stepping = sign(direction);
    vec3 delta = abs(1.0 / direction);
    vec3 next = (vec3(cell) + max(stepping, 0.0) - eye) / direction;
    // The face the ray came in by: the box's, at first...
    vec3 lows = min(-eye / direction, (size - eye) / direction);
    vec3 normal = span.x > 0.0 ? -stepping * vec3(greaterThanEqual(lows, vec3(span.x - 1e-4))) : vec3(0.0);
    float entered = span.x;

    vec3 water = vec3(0.0);
    float through = 1.0;
    vec3 shade = background;

    for (int i = 0; i < 400; i++) {
        uint kind = at(cell);
        if (kind != EMPTY) {
            vec3 hit = eye + direction * entered;
            vec3 inside = clamp(hit - vec3(cell), 0.0, 1.0);

            if (kind == WATER) {
                // Water tints what lies behind it once, and lets the ray carry on...
                if (through == 1.0) {
                    float ripple = normal.y > 0.5 ? 0.06 * sin(time * 2.0 + float(cell.x) * 0.9 + float(cell.z) * 0.7) : 0.0;
                    water = colors[WATER] * (0.85 + ripple);
                    through = 0.45;
                }
            } else {
                vec3 base = colors[kind];
                if (kind == FLOOR) base = ((cell.x / 8 + cell.z / 8) % 2 == 0) ? base : mix(base, sky[1], 0.6);
                if (kind == SAND) base *= 0.9 + 0.14 * grain(cell);

                float light = normal.y > 0.5 ? 1.0 : (abs(normal.x) > 0.5 ? 0.82 : 0.7);
                if (normal.y > -0.5 && shaded(hit + normal * 1e-3)) light *= 0.72;

                // A dark seam where faces meet, so blocks read as blocks...
                vec3 edge = min(inside, 1.0 - inside) + abs(normal) * 1.0;
                float seam = min(min(edge.x, edge.y), edge.z);
                if (kind != SAND && kind != FLOOR) light *= mix(0.86, 1.0, smoothstep(0.02, 0.08, seam));

                shade = base * light;

                // What a press will build on, or take away...
                if (cursorMode > 0 && cell == cursor && (cursorMode == 2 || ivec3(normal) == cursorNormal)) {
                    float outline = 1.0 - smoothstep(0.06, 0.1, seam);
                    shade = mix(shade, cursorMode == 2 ? vec3(1.0, 0.18, 0.13) : vec3(1.0, 0.95, 0.0), max(outline, 0.35));
                }
                break;
            }
        }

        float t = min(min(next.x, next.y), next.z);
        if (t > span.y) break;
        entered = t;
        if (next.x <= next.y && next.x <= next.z) { cell.x += int(stepping.x); next.x += delta.x; normal = vec3(-stepping.x, 0, 0); }
        else if (next.y <= next.z) { cell.y += int(stepping.y); next.y += delta.y; normal = vec3(0, -stepping.y, 0); }
        else { cell.z += int(stepping.z); next.z += delta.z; normal = vec3(0, 0, -stepping.z); }
    }

    color = vec4(mix(water, shade, through), 1.0);
}`
