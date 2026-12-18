import {
  CAMERA_GLSL,
  bufferInstanceData,
  linkProgram,
  setupInstanceAttributes,
  type GlProgram,
} from "./glUtils";

export const WIRE_STRIDE_FLOATS = 17;

const VERT = `#version 300 es
${CAMERA_GLSL}
layout(location = 0) in vec2 a_corner;
layout(location = 1) in vec4 a_rect;
layout(location = 5) in float a_kind;
layout(location = 6) in vec4 a_geom;
layout(location = 10) in vec4 a_color;
layout(location = 14) in vec4 a_extra;
out vec2 v_world;
out float v_kind;
out vec4 v_geom;
out vec4 v_color;
out vec4 v_extra;
void main() {
  vec2 world = a_rect.xy + a_corner * a_rect.zw;
  gl_Position = vec4(worldToClip(world), 0.0, 1.0);
  v_world = world;
  v_kind = a_kind;
  v_geom = a_geom;
  v_color = a_color;
  v_extra = a_extra;
}
`;

const FRAG = `#version 300 es
precision highp float;
in vec2 v_world;
in float v_kind;
in vec4 v_geom;
in vec4 v_color;
in vec4 v_extra;
out vec4 outColor;

float segmentDistance(vec2 p, vec2 a, vec2 b) {
  vec2 pa = p - a;
  vec2 ba = b - a;
  float h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
  return length(pa - ba * h);
}

float triangleDist(vec2 p) {
  // Signed distance-ish mask for a triangle pointing along +x in local space.
  vec2 a = vec2(1.0, 0.0);
  vec2 b = vec2(-0.8, 0.75);
  vec2 c = vec2(-0.8, -0.75);
  vec2 e0 = b - a; vec2 e1 = c - b; vec2 e2 = a - c;
  vec2 v0 = p - a; vec2 v1 = p - b; vec2 v2 = p - c;
  float s = sign(e0.x * e2.y - e0.y * e2.x);
  vec2 d0 = vec2(dot(v0, vec2(e0.y, -e0.x)), dot(v0, vec2(e2.y, -e2.x))) * s;
  vec2 d1 = vec2(dot(v1, vec2(e1.y, -e1.x)), dot(v1, vec2(e0.y, -e0.x))) * s;
  vec2 d2 = vec2(dot(v2, vec2(e2.y, -e2.x)), dot(v2, vec2(e1.y, -e1.x))) * s;
  vec2 d = max(max(d0, d1), d2);
  return d.x > 0.0 && d.y > 0.0 ? length(max(d, 0.0)) : max(d.x, d.y);
}

void main() {
  float width = max(v_extra.x, 1.0);
  float dash = v_extra.y;
  vec4 color = v_color;
  float alpha = 0.0;
  if (v_kind < 0.5) {
    // Straight horizontal/vertical segment.
    float dist = segmentDistance(v_world, v_geom.xy, v_geom.zw);
    alpha = 1.0 - smoothstep(width * 0.5 - 0.6, width * 0.5 + 0.6, dist);
    if (dash > 0.0) {
      float along = length(v_world - v_geom.xy);
      alpha *= step(0.55, fract(along / dash));
    }
  } else if (v_kind < 1.5) {
    // Analytical quarter-circle bend. geom = center.xy, radius, quadrant.
    vec2 local = v_world - v_geom.xy;
    float quadrant = v_geom.w;
    vec2 signMask = quadrant < 0.5 ? vec2(1.0, 1.0) : quadrant < 1.5 ? vec2(-1.0, 1.0) : quadrant < 2.5 ? vec2(-1.0, -1.0) : vec2(1.0, -1.0);
    vec2 q = local * signMask;
    float dist = abs(length(local) - v_geom.z) - width * 0.5;
    alpha = 1.0 - smoothstep(-0.6, 0.6, dist);
    if (q.x < -0.75 || q.y < -0.75) alpha = 0.0;
  } else {
    // Orthogonal arrowhead. geom = tip.xy, angle, size.
    vec2 local = v_world - v_geom.xy;
    float c = cos(-v_geom.z);
    float s = sin(-v_geom.z);
    vec2 rotated = vec2(local.x * c - local.y * s, local.x * s + local.y * c) / max(v_geom.w, 1.0);
    float dist = triangleDist(rotated);
    float aa = max(fwidth(dist), 0.02);
    alpha = 1.0 - smoothstep(-aa, aa, dist);
  }
  if (alpha < 0.01) discard;
  outColor = vec4(color.rgb * color.a * alpha, color.a * alpha);
}
`;

export class WireProgram {
  readonly gl: WebGL2RenderingContext;
  readonly glProgram: GlProgram;
  private vao: WebGLVertexArrayObject | null = null;
  private instanceBuffer: WebGLBuffer | null = null;
  private quadBuffer: WebGLBuffer | null = null;

  constructor(gl: WebGL2RenderingContext) {
    this.gl = gl;
    this.glProgram = linkProgram(gl, VERT, FRAG, ["u_camera", "u_viewport"]);
  }

  init(): void {
    const gl = this.gl;
    this.vao = gl.createVertexArray();
    this.quadBuffer = gl.createBuffer();
    gl.bindVertexArray(this.vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.quadBuffer);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([0, 0, 1, 0, 0, 1, 1, 1]), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    gl.bindVertexArray(null);
    this.instanceBuffer = gl.createBuffer();
    if (this.vao && this.instanceBuffer) {
      setupInstanceAttributes(gl, this.vao, this.instanceBuffer, WIRE_STRIDE_FLOATS, [
        { location: 1, size: 4 },
        { location: 5, size: 1 },
        { location: 6, size: 4 },
        { location: 10, size: 4 },
        { location: 14, size: 4 },
      ]);
    }
  }

  draw(
    instances: Float32Array,
    camera: [number, number, number, number],
    viewport: [number, number],
  ): void {
    const count = Math.floor(instances.length / WIRE_STRIDE_FLOATS);
    if (count === 0) return;
    const gl = this.gl;
    if (!this.vao || !this.instanceBuffer) this.init();
    if (!this.vao || !this.instanceBuffer) return;
    gl.useProgram(this.glProgram.program);
    gl.uniform4f(this.glProgram.uniforms.u_camera, ...camera);
    gl.uniform2f(this.glProgram.uniforms.u_viewport, ...viewport);
    bufferInstanceData(gl, this.instanceBuffer, instances);
    gl.bindVertexArray(this.vao);
    gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, count);
    gl.bindVertexArray(null);
  }

  dispose(): void {
    if (this.vao) this.gl.deleteVertexArray(this.vao);
    if (this.instanceBuffer) this.gl.deleteBuffer(this.instanceBuffer);
    if (this.quadBuffer) this.gl.deleteBuffer(this.quadBuffer);
    this.gl.deleteProgram(this.glProgram.program);
  }
}
