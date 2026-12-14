#version 300 es
precision highp float;

layout(location = 0) in vec3 a_pos;   // relative to the surface's base
layout(location = 1) in vec4 a_rgba;

uniform mat4 u_mvp;   // projection * rotation-only view * (base - eye)

out vec4 v_color;

void main() {
  gl_Position = u_mvp * vec4(a_pos, 1.0);
  v_color = a_rgba;
}
