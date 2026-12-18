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

// Clips, positioned relative to the eye. A keep value above 0 keeps what is
// inside the shape, below 0 what is outside.
uniform int u_box_count;
uniform vec3 u_box_center[4];
uniform vec3 u_box_half[4];
uniform vec2 u_box_turn[4];   // cosine and sine of the box's turn
uniform float u_box_keep[4];
uniform int u_slab_count;
uniform vec3 u_slab_normal[4];
uniform vec3 u_slab_point[4];
uniform float u_slab_half[4];
uniform float u_slab_keep[4];
uniform vec3 u_height;        // lowest, highest, and keep (0 for no height clip)

// An agent's work shown as it happens: a front running out from a middle
// (all relative to the eye). Off when u_fx_on is 0.
uniform int u_fx_on;
uniform int u_fx_target;      // 0 every point in the box, 1 points with the painted bit, 2 classes in the mask
uniform vec3 u_fx_center;
uniform vec4 u_fx_front;      // how far the front has gone, its half width, the fade, pixels grown on it
uniform vec3 u_fx_glow;
uniform vec4 u_fx_ahead;      // the colour points ahead are pulled toward, and how far
uniform vec3 u_fx_min;
uniform vec3 u_fx_max;
uniform uint u_fx_mask[8];

out vec3 v_color;

bool clipped(vec3 rel) {
  for (int i = 0; i < 4; i++) {
    if (i >= u_box_count) break;
    vec3 d = rel - u_box_center[i];
    vec2 t = u_box_turn[i];
    vec3 q = vec3(d.x * t.x + d.y * t.y, d.y * t.x - d.x * t.y, d.z);
    bool inside = all(lessThanEqual(abs(q), u_box_half[i]));
    if (inside != (u_box_keep[i] > 0.0)) return true;
  }
  for (int i = 0; i < 4; i++) {
    if (i >= u_slab_count) break;
    bool inside = abs(dot(rel - u_slab_point[i], u_slab_normal[i])) <= u_slab_half[i];
    if (inside != (u_slab_keep[i] > 0.0)) return true;
  }
  if (u_height.z != 0.0) {
    bool inside = rel.z >= u_height.x && rel.z <= u_height.y;
    if (inside != (u_height.z > 0.0)) return true;
  }
  return false;
}

void main() {
  vec3 rel = a_pos + u_offset;
  if (clipped(rel)) {
    // Send the point where nothing is drawn.
    gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
    gl_PointSize = 1.0;
    v_color = vec3(0.0);
    return;
  }
  vec4 clip = u_view_proj * vec4(rel, 1.0);
  gl_Position = clip;

  float size = u_point_px;
  if (u_world_size > 0.0) {
    size = clamp(u_world_size * u_px_per_unit / max(clip.w, 1e-4), u_point_px, u_max_px);
  }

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

  if (u_fx_on == 1) {
    bool touched = all(greaterThanEqual(rel, u_fx_min)) && all(lessThanEqual(rel, u_fx_max));
    if (touched && u_fx_target == 1) {
      touched = (a_aux & 0x80000000u) != 0u;
    } else if (touched && u_fx_target == 2) {
      uint c = (a_aux >> 16) & 0xFFu;
      touched = ((u_fx_mask[int(c >> 5u)] >> (c & 31u)) & 1u) == 1u;
    }
    if (touched) {
      float width = max(u_fx_front.y, 1e-4);
      float gap = distance(rel, u_fx_center) - u_fx_front.x;
      vec3 shown = v_color;
      if (gap > width) {
        // Not reached yet.
        shown = mix(v_color, u_fx_ahead.rgb, u_fx_ahead.a);
      } else {
        // On the front, glowing; just behind it, a little of the glow left.
        float on = 1.0 - clamp(abs(gap) / width, 0.0, 1.0);
        float trail = gap < 0.0 ? exp(gap / (width * 3.0)) * 0.35 : 0.0;
        shown = mix(v_color, u_fx_glow, max(on, trail) * 0.9);
        size += on * u_fx_front.w * u_fx_front.z;
      }
      v_color = mix(v_color, shown, u_fx_front.z);
    }
  }
  gl_PointSize = size;
}
