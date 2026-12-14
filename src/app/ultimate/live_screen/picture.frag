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
uniform float scanlines;
uniform vec3 adjustments; // brightness offset, contrast gain, saturation gain

void main() {
    vec2 scale = output_size / source_rect.zw;
    vec2 pos = uv * source_rect.zw;
    vec2 sample_pos = source_rect.xy + clamp(pos, vec2(0.5), source_rect.zw - 0.5);
    vec3 color;
    if (sharp_bilinear) {
        // Nearest-neighbor plateaus, with a one-display-pixel blend across each edge.
        vec2 base = floor(sample_pos - 0.5) + 0.5;
        vec2 weight = clamp((sample_pos - base - 0.5) * max(scale, vec2(1.0)) + 0.5, 0.0, 1.0);
        vec2 step_uv = 1.0 / source_size;
        vec2 p = base * step_uv;
        vec3 top = mix(SAMPLE(image, p).rgb, SAMPLE(image, p + vec2(step_uv.x, 0.0)).rgb, weight.x);
        vec3 bottom = mix(SAMPLE(image, p + vec2(0.0, step_uv.y)).rgb,
                          SAMPLE(image, p + step_uv).rgb, weight.x);
        color = mix(top, bottom, weight.y);
    } else {
        color = SAMPLE(image, sample_pos / source_size).rgb;
    }
    float luma = dot(color, vec3(0.2126, 0.7152, 0.0722));
    color = (mix(vec3(luma), color, adjustments.z) - 0.5) * adjustments.y + 0.5 + adjustments.x;
    if (scanlines > 0.0) {
        // Center each beam on a source row. Fade the pattern at small sizes to avoid moiré.
        float gap = 0.5 + 0.5 * cos(6.2831853 * pos.y);
        color *= 1.0 - scanlines * smoothstep(1.0, 2.5, scale.y) * gap;
    }
    if (crt) {
        float stripe = mod(floor(uv.x * output_size.x), 3.0);
        vec3 mask = 1.0 - step(vec3(0.5), abs(stripe - vec3(0.0, 1.0, 2.0)));
        color *= mix(vec3(1.0), 0.92 + 0.08 * mask, smoothstep(2.0, 4.0, scale.x));
    }
    pixel = vec4(clamp(color, 0.0, 1.0), 1.0);
}
