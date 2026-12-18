#version 300 es
precision highp float;

// Depth shading: a pixel is darkened by how much nearer its neighbours are.
// It draws out edges and shape in clouds that carry no lighting of their own.

uniform sampler2D u_color;
uniform sampler2D u_depth;
uniform vec2 u_texel;      // one pixel in texture coordinates
uniform float u_strength;
uniform float u_near;
uniform float u_far;
uniform float u_ortho;     // 1 for a flat view

out vec4 o_color;

// Distance from the eye, from a stored depth.
float distance_of(float depth) {
  // A flat view has no eye distance; measure from a quarter-range in front
  // of the near plane so differences still read as a share of the range.
  if (u_ortho > 0.5) return (depth + 0.25) * (u_far - u_near);
  float z = depth * 2.0 - 1.0;
  return 2.0 * u_near * u_far / (u_far + u_near - z * (u_far - u_near));
}

void main() {
  vec2 uv = gl_FragCoord.xy * u_texel;
  vec3 color = texture(u_color, uv).rgb;
  float depth = texture(u_depth, uv).r;
  if (depth >= 1.0 || u_strength <= 0.0) {
    o_color = vec4(color, 1.0);
    return;
  }
  float here = log2(max(distance_of(depth), 1e-6));
  float nearer = 0.0;
  const vec2 around[4] = vec2[4](vec2(1.4, 0.0), vec2(-1.4, 0.0), vec2(0.0, 1.4), vec2(0.0, -1.4));
  for (int i = 0; i < 4; i++) {
    float d = texture(u_depth, uv + around[i] * u_texel).r;
    // Empty space behind is no reason to darken.
    if (d < 1.0) nearer += max(0.0, here - log2(max(distance_of(d), 1e-6)));
  }
  float shade = exp(-nearer * 0.25 * 300.0 * u_strength);
  o_color = vec4(color * shade, 1.0);
}
