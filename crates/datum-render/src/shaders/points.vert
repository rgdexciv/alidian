#version 300 es
precision highp float;

layout(location = 0) in vec3 a_pos;   // relative to the node's corner
layout(location = 1) in vec4 a_rgba;
layout(location = 2) in uint a_aux;   // intensity | class << 16 | return << 24

uniform mat4 u_view_proj;   // projection * rotation-only view
uniform vec3 u_offset;      // node corner minus eye
uniform float u_point_px;   // fixed size in device pixels
uniform float u_atten;      // above 0: size is u_atten / distance
uniform float u_max_px;

out vec4 v_color;

void main() {
  vec4 clip = u_view_proj * vec4(a_pos + u_offset, 1.0);
  gl_Position = clip;
  float size = u_point_px;
  if (u_atten > 0.0) {
    size = clamp(u_atten / max(clip.w, 1e-4), u_point_px, u_max_px);
  }
  gl_PointSize = size;
  v_color = a_rgba;
}
