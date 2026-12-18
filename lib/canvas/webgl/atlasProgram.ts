import {
  CAMERA_GLSL,
  bufferInstanceData,
  linkProgram,
  setupInstanceAttributes,
  type GlProgram,
} from "./glUtils";

export const ATLAS_STRIDE_FLOATS = 16;

const VERT = `#version 300 es
${CAMERA_GLSL}
layout(location = 0) in vec2 a_corner;
layout(location = 1) in vec4 a_rect;
layout(location = 5) in vec4 a_uv;
layout(location = 9) in vec4 a_tint;
layout(location = 13) in vec4 a_params;
out vec2 v_uv;
out vec4 v_tint;
out vec4 v_params;
void main() {
  vec2 world = a_rect.xy + a_corner * a_rect.zw;
  gl_Position = vec4(worldToClip(world), 0.0, 1.0);
  v_uv = mix(a_uv.xy, a_uv.zw, a_corner);
  v_tint = a_tint;
  v_params = a_params;
}
`;

const FRAG = `#version 300 es
precision highp float;
uniform sampler2D u_atlas;
in vec2 v_uv;
in vec4 v_tint;
in vec4 v_params;
out vec4 outColor;
void main() {
  vec4 tex = texture(u_atlas, v_uv);
  // params.w: 0 = text / alpha mask tinted by a_tint, 1 = native multicolour icon.
  vec4 color = v_params.w > 0.5 ? tex : vec4(v_tint.rgb, tex.a * v_tint.a);
  color.rgb *= color.a;
  if (color.a < 0.004) discard;
  outColor = color;
}
`;

export class AtlasProgram {
  readonly gl: WebGL2RenderingContext;
  readonly glProgram: GlProgram;
  private vao: WebGLVertexArrayObject | null = null;
  private instanceBuffer: WebGLBuffer | null = null;
  private quadBuffer: WebGLBuffer | null = null;
  private texture: WebGLTexture | null = null;

  constructor(gl: WebGL2RenderingContext) {
    this.gl = gl;
    this.glProgram = linkProgram(gl, VERT, FRAG, ["u_camera", "u_viewport", "u_atlas"]);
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
      setupInstanceAttributes(gl, this.vao, this.instanceBuffer, ATLAS_STRIDE_FLOATS, [
        { location: 1, size: 4 },
        { location: 5, size: 4 },
        { location: 9, size: 4 },
        { location: 13, size: 4 },
      ]);
    }
    this.texture = gl.createTexture();
    if (this.texture) {
      gl.bindTexture(gl.TEXTURE_2D, this.texture);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    }
  }

  uploadAtlas(source: HTMLCanvasElement | OffscreenCanvas): void {
    const gl = this.gl;
    if (!this.texture) this.init();
    if (!this.texture) return;
    gl.bindTexture(gl.TEXTURE_2D, this.texture);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
    gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, false);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, source);
    gl.generateMipmap(gl.TEXTURE_2D);
  }

  draw(
    instances: Float32Array,
    camera: [number, number, number, number],
    viewport: [number, number],
  ): void {
    const count = Math.floor(instances.length / ATLAS_STRIDE_FLOATS);
    if (count === 0 || !this.texture) return;
    const gl = this.gl;
    if (!this.vao || !this.instanceBuffer) this.init();
    if (!this.vao || !this.instanceBuffer || !this.texture) return;
    gl.useProgram(this.glProgram.program);
    gl.uniform4f(this.glProgram.uniforms.u_camera, ...camera);
    gl.uniform2f(this.glProgram.uniforms.u_viewport, ...viewport);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this.texture);
    gl.uniform1i(this.glProgram.uniforms.u_atlas, 0);
    bufferInstanceData(gl, this.instanceBuffer, instances);
    gl.bindVertexArray(this.vao);
    gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, count);
    gl.bindVertexArray(null);
  }

  dispose(): void {
    if (this.vao) this.gl.deleteVertexArray(this.vao);
    if (this.instanceBuffer) this.gl.deleteBuffer(this.instanceBuffer);
    if (this.quadBuffer) this.gl.deleteBuffer(this.quadBuffer);
    if (this.texture) this.gl.deleteTexture(this.texture);
    this.gl.deleteProgram(this.glProgram.program);
  }
}
