import { CAMERA_GLSL, linkProgram, type GlProgram } from "./glUtils";

const VERT = `#version 300 es
out vec2 v_clip;
void main() {
  // Full-screen triangle generated from gl_VertexID; no VBO.
  vec2 pos = vec2((gl_VertexID == 1) ? 3.0 : -1.0, (gl_VertexID == 2) ? 3.0 : -1.0);
  v_clip = pos;
  gl_Position = vec4(pos, 0.0, 1.0);
}
`;

const FRAG = `#version 300 es
precision highp float;
${CAMERA_GLSL}
uniform vec4 u_bg;
uniform vec4 u_gridMinor;
uniform vec4 u_gridMajor;
uniform float u_zoom;
in vec2 v_clip;
out vec4 outColor;

float gridLine(vec2 world, float step, float width) {
  vec2 coord = world / step;
  vec2 grid = abs(fract(coord - 0.5) - 0.5) / fwidth(coord);
  float line = min(grid.x, grid.y);
  return 1.0 - min(line / width, 1.0);
}

void main() {
  vec2 screen = vec2((v_clip.x * 0.5 + 0.5) * u_viewport.x, (1.0 - (v_clip.y * 0.5 + 0.5)) * u_viewport.y);
  vec2 world = screen / u_camera.z + u_camera.xy;
  vec4 color = u_bg;
  // Minor 24px grid fades out when zoomed far out; major 120px grid anchors the lanes.
  float minorFade = smoothstep(0.18, 0.55, u_zoom);
  float minor = gridLine(world, 24.0, 0.9) * minorFade;
  float major = gridLine(world, 120.0, 1.0);
  color = mix(color, u_gridMinor, minor * u_gridMinor.a);
  color = mix(color, u_gridMajor, major * u_gridMajor.a);
  outColor = color;
}
`;

export class GridProgram {
  readonly gl: WebGL2RenderingContext;
  readonly glProgram: GlProgram;
  private vao: WebGLVertexArrayObject | null = null;

  constructor(gl: WebGL2RenderingContext) {
    this.gl = gl;
    this.glProgram = linkProgram(gl, VERT, FRAG, [
      "u_camera",
      "u_viewport",
      "u_bg",
      "u_gridMinor",
      "u_gridMajor",
      "u_zoom",
    ]);
  }

  init(): void {
    this.vao = this.gl.createVertexArray();
  }

  draw(camera: [number, number, number, number], viewport: [number, number], colors: {
    bg: [number, number, number, number];
    minor: [number, number, number, number];
    major: [number, number, number, number];
  }): void {
    const gl = this.gl;
    if (!this.vao) this.init();
    gl.useProgram(this.glProgram.program);
    gl.bindVertexArray(this.vao);
    gl.uniform4f(this.glProgram.uniforms.u_camera, ...camera);
    gl.uniform2f(this.glProgram.uniforms.u_viewport, ...viewport);
    gl.uniform4f(this.glProgram.uniforms.u_bg, ...colors.bg);
    gl.uniform4f(this.glProgram.uniforms.u_gridMinor, ...colors.minor);
    gl.uniform4f(this.glProgram.uniforms.u_gridMajor, ...colors.major);
    gl.uniform1f(this.glProgram.uniforms.u_zoom, camera[2]);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    gl.bindVertexArray(null);
  }

  dispose(): void {
    if (this.vao) this.gl.deleteVertexArray(this.vao);
    this.gl.deleteProgram(this.glProgram.program);
  }
}
