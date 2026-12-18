import {
  CAMERA_GLSL,
  bufferInstanceData,
  linkProgram,
  setupInstanceAttributes,
  type GlProgram,
} from "./glUtils";

export const BOX_STRIDE_FLOATS = 16;

const VERT = `#version 300 es
${CAMERA_GLSL}
layout(location = 0) in vec2 a_corner;
layout(location = 1) in vec4 a_rect;
layout(location = 5) in vec4 a_fill;
layout(location = 9) in vec4 a_stroke;
layout(location = 13) in vec4 a_params;
out vec2 v_local;
out vec2 v_size;
out vec4 v_fill;
out vec4 v_stroke;
out vec4 v_params;
void main() {
  vec2 world = a_rect.xy + a_corner * a_rect.zw;
  gl_Position = vec4(worldToClip(world), 0.0, 1.0);
  v_local = a_corner * a_rect.zw;
  v_size = a_rect.zw;
  v_fill = a_fill;
  v_stroke = a_stroke;
  v_params = a_params;
}
`;

const FRAG = `#version 300 es
precision highp float;
in vec2 v_local;
in vec2 v_size;
in vec4 v_fill;
in vec4 v_stroke;
in vec4 v_params;
out vec4 outColor;

float sdRoundedBox(vec2 p, vec2 b, float r) {
  vec2 q = abs(p) - b + r;
  return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

void main() {
  float radius = v_params.x;
  float strokeWidth = max(v_params.y, 0.45);
  float dashPeriod = v_params.z;
  float flags = v_params.w;
  vec2 center = v_size * 0.5;
  float alpha = 1.0;
  vec4 color = v_fill;

  if (flags > 1.5 && flags < 2.5) {
    // Circular port / badge dot.
    float dist = length(v_local - center) - min(v_size.x, v_size.y) * 0.5;
    float aa = fwidth(dist);
    alpha = 1.0 - smoothstep(-aa, aa, dist);
    color = v_fill;
  } else if (flags > 2.5 && flags < 3.5) {
    // Pill status badge.
    float r = min(v_size.x, v_size.y) * 0.5;
    float dist = sdRoundedBox(v_local - center, center, r);
    float aa = fwidth(dist);
    float inside = 1.0 - smoothstep(-aa, aa, dist);
    float border = smoothstep(-strokeWidth - aa, -strokeWidth + aa, dist) * inside;
    color = mix(v_fill, v_stroke, border);
    alpha = inside;
  } else if (flags > 4.5) {
    // Flat header band / lane strip.
    color = v_fill;
    alpha = v_fill.a;
  } else {
    float dist = sdRoundedBox(v_local - center, center, min(radius, min(center.x, center.y)));
    float aa = max(fwidth(dist), 0.75);
    float inside = 1.0 - smoothstep(-aa, aa, dist);
    float edge = smoothstep(-strokeWidth - aa - 0.5, -strokeWidth + aa, dist);
    // Keep borders crisp at every zoom: hairline at low zoom, thick on hover/selection.
    vec4 fill = v_fill;
    vec4 stroke = v_stroke;
    if (dashPeriod > 0.0) {
      float perimeter = (v_local.x + v_local.y);
      float dash = step(0.5, fract(perimeter / dashPeriod));
      stroke.a *= dash;
      fill.a *= 0.55 + 0.45 * dash;
    }
    color = mix(fill, stroke, edge);
    alpha = inside * max(fill.a, stroke.a);
    if (flags > 0.5 && flags < 1.5) {
      // Dashed ghost shell.
      alpha = inside * mix(fill.a * 0.5, stroke.a * edge, 0.85);
    }
  }
  if (alpha < 0.002) discard;
  outColor = vec4(color.rgb * color.a * alpha, color.a * alpha);
}
`;

export class BoxProgram {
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
    gl.bufferData(
      gl.ARRAY_BUFFER,
      new Float32Array([0, 0, 1, 0, 0, 1, 1, 1]),
      gl.STATIC_DRAW,
    );
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    gl.bindVertexArray(null);
    this.instanceBuffer = gl.createBuffer();
    if (this.vao && this.instanceBuffer) {
      setupInstanceAttributes(gl, this.vao, this.instanceBuffer, BOX_STRIDE_FLOATS, [
        { location: 1, size: 4 },
        { location: 5, size: 4 },
        { location: 9, size: 4 },
        { location: 13, size: 4 },
      ]);
    }
  }

  draw(
    instances: Float32Array,
    camera: [number, number, number, number],
    viewport: [number, number],
  ): void {
    const count = Math.floor(instances.length / BOX_STRIDE_FLOATS);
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
