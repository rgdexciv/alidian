#version 300 es
precision highp float;

layout(location = 0) in vec3 a_pos;   // relative to the eye
layout(location = 1) in vec4 a_rgba;

uniform mat4 u_view_proj;   // projection * rotation-only view

out vec4 v_color;

void main() {
  gl_Position = u_view_proj * vec4(a_pos, 1.0);
  v_color = a_rgba;
}
