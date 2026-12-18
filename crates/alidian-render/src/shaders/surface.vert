#version 300 es
precision highp float;

layout(location = 0) in vec3 a_pos;   // relative to the surface's base
layout(location = 1) in vec4 a_rgba;

uniform mat4 u_mvp;   // projection * rotation-only view * (base - eye)
uniform vec2 u_rise;  // how far it has risen (1 in place), and its lowest height

out vec4 v_color;

void main() {
  vec3 p = vec3(a_pos.xy, u_rise.y + (a_pos.z - u_rise.y) * u_rise.x);
  gl_Position = u_mvp * vec4(p, 1.0);
  v_color = a_rgba;
}
