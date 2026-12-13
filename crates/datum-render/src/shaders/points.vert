#version 300 es
precision highp float;
precision highp int;

layout(location = 0) in vec3 a_pos;   // relative to the node's corner
layout(location = 1) in vec4 a_rgba;
layout(location = 2) in uint a_aux;   // intensity | class << 16 | return << 24

uniform mat4 u_view_proj;     // projection * rotation-only view
uniform vec3 u_offset;        // node corner minus eye
uniform float u_point_px;     // set size in device pixels
uniform float u_world_size;   // above 0: points are at least this large in the world
uniform float u_px_per_unit;  // pixels a world unit covers at distance 1, or everywhere in a flat view
uniform float u_max_px;

uniform int u_mode;           // 0 colour, 1 intensity, 2 height, 3 class, 4 return, 5 distance, 6 one colour
uniform vec2 u_range;         // the values at the two ends of the ramp
uniform float u_base_z;       // height of the node's corner
uniform vec3 u_single;
uniform sampler2D u_ramp;     // 256 x 1
uniform sampler2D u_classes;  // 256 x 1

out vec3 v_color;

void main() {
  vec3 rel = a_pos + u_offset;
  vec4 clip = u_view_proj * vec4(rel, 1.0);
  gl_Position = clip;

  float size = u_point_px;
  if (u_world_size > 0.0) {
    size = clamp(u_world_size * u_px_per_unit / max(clip.w, 1e-4), u_point_px, u_max_px);
  }
  gl_PointSize = size;

  if (u_mode == 0) {
    v_color = a_rgba.rgb;
  } else if (u_mode == 3) {
    v_color = texelFetch(u_classes, ivec2(int((a_aux >> 16) & 0xFFu), 0), 0).rgb;
  } else if (u_mode == 6) {
    v_color = u_single;
  } else {
    float value;
    if (u_mode == 1) {
      value = float(a_aux & 0xFFFFu);
    } else if (u_mode == 2) {
      value = a_pos.z + u_base_z;
    } else if (u_mode == 4) {
      value = float((a_aux >> 24) & 0xFu);
    } else {
      value = length(rel);
    }
    float t = clamp((value - u_range.x) / max(u_range.y - u_range.x, 1e-6), 0.0, 1.0);
    // Sample at texel centres so the two ends are the two end colours.
    v_color = texture(u_ramp, vec2(t * (255.0 / 256.0) + 0.5 / 256.0, 0.5)).rgb;
  }
}
