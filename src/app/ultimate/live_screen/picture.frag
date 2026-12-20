#ifdef GL_ES
precision highp float;
#endif
#if MODERN
in vec2 uv;
out vec4 pixel;
#define SAMPLE texture
#else
varying vec2 uv;
#define pixel gl_FragColor
#define SAMPLE texture2D
#endif

uniform sampler2D image;
uniform vec2 source_size;
uniform vec4 source_rect; // first pixel and visible size in texture pixels
uniform vec2 output_size;
uniform bool sharp_bilinear;
uniform bool crt;
uniform float degauss; // signed, damped field, zero for normal playback and captures
uniform float scanlines;
uniform vec3 adjustments; // brightness offset, contrast gain, saturation gain

uniform vec4 tube; // curvature, bloom, edge shading, beam spread
uniform vec3 phosphor; // strength, pattern, size in output pixels
const vec3 weights = vec3(0.2126, 0.7152, 0.0722);

uniform vec3 signal_fx; // warmth, chroma spread, horizontal blur

vec3 read_pixel(vec2 coord) {
    vec2 low = source_rect.xy + 0.5;
    vec2 high = source_rect.xy + source_rect.zw - 0.5;
    return SAMPLE(image, clamp(coord, low, high) / source_size).rgb;
}

vec3 phosphor_input(vec2 coord) {
    vec3 rgb = read_pixel(coord);
    if (!crt) return rgb;
    if (signal_fx.y + signal_fx.z > 0.0) {
        vec2 dx = vec2(1.0, 0.0);
        vec3 pair = (read_pixel(coord - dx) + read_pixel(coord + dx)) * 0.5;
        vec3 blur = mix(rgb, pair, 0.5 * signal_fx.z);
        // Chroma trails to the right while the luma edge stays readable.
        vec3 smear = mix(pair, read_pixel(coord - 2.0 * dx), 0.35);
        vec3 delta = smear - blur;
        rgb = blur + signal_fx.y * (delta - dot(delta, weights));
    }
    return rgb * vec3(1.0 + signal_fx.x, 1.0, 1.0 - signal_fx.x);
}

vec3 adjust(vec3 rgb) {
    float luma = dot(rgb, weights);
    return (mix(vec3(luma), rgb, adjustments.z) - 0.5) * adjustments.y + 0.5 + adjustments.x;
}

vec3 glow_at(vec2 pos) {
    vec2 coord = clamp(pos, vec2(0.5), source_rect.zw - 0.5);
    vec3 c = clamp(adjust(phosphor_input(source_rect.xy + coord)), 0.0, 1.0);
    return c * c;
}

void main() {
    vec2 scale = output_size / source_rect.zw;
    vec2 p = uv * 2.0 - 1.0;
    vec2 pos = uv * source_rect.zw;
    if ((crt && tube.x > 0.0) || degauss != 0.0) {
        vec2 warped = p;
        if (crt) warped *= 1.0 + tube.x * p.yx * p.yx;
        // A decaying magnetic field twists the raster most at the edges.
        warped += degauss * vec2(-p.y, p.x) * (0.038 + 0.055 * dot(p, p));
        if (max(abs(warped.x), abs(warped.y)) >= 1.0) {
            pixel = vec4(0.0, 0.0, 0.0, 1.0);
            return;
        }
        pos = (warped * 0.5 + 0.5) * source_rect.zw;
    }
    vec2 sample_pos = source_rect.xy + clamp(pos, vec2(0.5), source_rect.zw - 0.5);
    vec3 color;
    if (sharp_bilinear) {
        // Nearest-neighbor plateaus, with a one-display-pixel blend across each edge.
        vec2 base = floor(sample_pos - 0.5) + 0.5;
        vec2 weight = clamp((sample_pos - base - 0.5) * max(scale, vec2(1.0)) + 0.5, 0.0, 1.0);
        vec3 top = mix(phosphor_input(base), phosphor_input(base + vec2(1.0, 0.0)), weight.x);
        vec3 bottom = mix(phosphor_input(base + vec2(0.0, 1.0)), phosphor_input(base + 1.0), weight.x);
        color = mix(top, bottom, weight.y);
    } else {
        color = phosphor_input(floor(sample_pos) + 0.5);
    }
    if (degauss != 0.0) {
        vec2 shift = 3.5 * degauss * vec2(1.0 + p.y, p.x);
        color.r = phosphor_input(sample_pos + shift).r;
        color.b = phosphor_input(sample_pos - shift).b;
        color *= 1.0 - 0.18 * abs(degauss);
    }
    color = adjust(color);
    if (crt && tube.y > 0.0) {
        vec2 centre = floor(pos) + 0.5;
        vec2 dx = vec2(1.0, 0.0);
        vec3 halo = glow_at(centre - dx) + glow_at(centre + dx)
                  + glow_at(centre - dx.yx) + glow_at(centre + dx.yx);
        color += tube.y * 0.125 * halo * (1.0 - clamp(color, 0.0, 1.0));
    }
    if (scanlines > 0.0) {
        // Center each beam on a source row. Fade the pattern at small sizes to avoid moiré.
        float gap = 0.5 + 0.5 * cos(6.2831853 * pos.y);
        if (crt) gap *= 1.0 - tube.w * clamp(dot(color, weights), 0.0, 1.0);
        color *= 1.0 - scanlines * smoothstep(1.0, 2.5, scale.y) * gap;
    }
    if (crt) {
        float radius = dot(p, p) * 0.5;
        color *= 1.0 - tube.z * radius * radius;
        // Keep the mask fixed to the glass, independent of video scaling and curvature.
        vec2 cell = (floor(uv * output_size) + 0.5) / phosphor.z;
        float stripe = mod(floor(cell.x), 3.0);
        if (phosphor.y == 1.0) {
            cell.x += 4.5 * mod(floor(cell.y / 3.0), 2.0);
            vec2 delta = mod(cell, 3.0) - 1.5;
            stripe = dot(delta, delta) < 1.25 * 1.25 ? mod(floor(cell.x / 3.0), 3.0) : 3.0;
        } else if (phosphor.y == 2.0) {
            cell.y += 3.0 * mod(floor(cell.x / 9.0), 2.0);
            stripe = mod(cell.x, 3.0) < 2.0 && mod(cell.y, 6.0) < 5.0
                ? mod(floor(cell.x / 3.0), 3.0) : 3.0;
        }
        vec3 mask = 1.0 - step(vec3(0.5), abs(stripe - vec3(0.0, 1.0, 2.0)));
        color *= 1.0 - phosphor.x * (1.0 - mask);
    }
    pixel = vec4(clamp(color, 0.0, 1.0), 1.0);
}
