// SPDX-License-Identifier: MIT OR Apache-2.0
//! Delegates `Renderer2D` queue, camera, and cache methods to `self.shared`.

macro_rules! delegate_renderer2d_to_shared {
    () => {
        fn begin_frame(&mut self) -> anyhow::Result<()> {
            self.shared.begin_frame();
            Ok(())
        }

        fn set_environment(&mut self, env: &crate::RenderEnvironment) {
            self.shared.env = env.clone();
        }

        fn submit_point_light(&mut self, light: crate::PointLightCmd) {
            self.shared.point_lights.push(light);
        }

        fn submit_directional_light(&mut self, light: crate::DirectionalLightCmd) {
            self.shared.dir_lights.push(light);
        }

        fn submit_light_occluder(&mut self, occluder: crate::LightOccluderCmd) {
            self.shared.occluders.push(occluder);
        }

        fn submit_sprite(&mut self, cmd: crate::DrawSpriteCmd<'_>) -> anyhow::Result<()> {
            self.shared.queue_sprite_cmd(cmd)
        }

        fn draw_sprite(
            &mut self,
            texture: &str,
            pos: (f64, f64),
            rotation: f64,
        ) -> anyhow::Result<()> {
            self.shared.queue_sprite(texture, pos, rotation as f32)
        }

        fn draw_sprite_frame(
            &mut self,
            texture: &str,
            frame: Option<&str>,
            pos: (f64, f64),
            rotation: f64,
        ) -> anyhow::Result<()> {
            self.shared
                .queue_sprite_frame(texture, frame, pos, rotation as f32)
        }

        fn draw_sprite_layered(
            &mut self,
            texture: &str,
            frame: Option<&str>,
            pos: (f64, f64),
            rotation: f64,
            z_index: i32,
        ) -> anyhow::Result<()> {
            self.draw_sprite_tinted(texture, frame, pos, rotation, z_index, [255, 255, 255, 255])
        }

        fn draw_sprite_tinted(
            &mut self,
            texture: &str,
            frame: Option<&str>,
            pos: (f64, f64),
            rotation: f64,
            z_index: i32,
            color: [u8; 4],
        ) -> anyhow::Result<()> {
            self.shared
                .queue_sprite_tinted(texture, frame, pos, rotation as f32, z_index, color)
        }

        fn draw_sprite_uv(
            &mut self,
            texture: &str,
            uv: [f32; 4],
            size_px: (f32, f32),
            pos: (f64, f64),
            rotation: f64,
            z_index: i32,
        ) -> anyhow::Result<()> {
            self.draw_sprite_uv_tinted(
                texture,
                uv,
                size_px,
                pos,
                rotation,
                z_index,
                [255, 255, 255, 255],
            )
        }

        fn draw_sprite_uv_tinted(
            &mut self,
            texture: &str,
            uv: [f32; 4],
            size_px: (f32, f32),
            pos: (f64, f64),
            rotation: f64,
            z_index: i32,
            color: [u8; 4],
        ) -> anyhow::Result<()> {
            self.shared
                .queue_sprite_uv(texture, uv, size_px, pos, rotation as f32, z_index, color)
        }

        fn draw_rect(
            &mut self,
            pos: (f64, f64),
            size: (f64, f64),
            color: [u8; 4],
        ) -> anyhow::Result<()> {
            self.shared.queue_rect(pos, size, color);
            Ok(())
        }

        fn draw_rect_layered(
            &mut self,
            pos: (f64, f64),
            size: (f64, f64),
            color: [u8; 4],
            z_index: i32,
        ) -> anyhow::Result<()> {
            self.shared.queue_rect_layered(pos, size, color, z_index);
            Ok(())
        }

        fn draw_line_layered(
            &mut self,
            from: (f64, f64),
            to: (f64, f64),
            color: [u8; 4],
            thickness: f64,
            z_index: i32,
        ) -> anyhow::Result<()> {
            self.shared
                .queue_line_layered(from, to, color, thickness, z_index);
            Ok(())
        }

        fn draw_text(
            &mut self,
            text: &str,
            pos: (f64, f64),
            size: f32,
            color: [u8; 4],
        ) -> anyhow::Result<()> {
            self.shared.draw_text_queued(text, pos, size, color);
            Ok(())
        }

        fn draw_text_layered(
            &mut self,
            text: &str,
            pos: (f64, f64),
            size: f32,
            color: [u8; 4],
            z_index: i32,
        ) -> anyhow::Result<()> {
            self.shared
                .draw_text_queued_layered(text, pos, size, color, z_index);
            Ok(())
        }

        fn set_default_font(&mut self, font_path: Option<&str>) {
            self.shared.set_default_font(font_path);
        }

        fn draw_text_font(
            &mut self,
            text: &str,
            pos: (f64, f64),
            size: f32,
            color: [u8; 4],
            font: Option<&str>,
            z_index: i32,
        ) -> anyhow::Result<()> {
            self.shared
                .draw_text_queued_font(text, pos, size, color, font, z_index);
            Ok(())
        }

        fn set_camera(&mut self, pos: (f64, f64), zoom: f64) {
            self.shared.set_camera(pos, zoom);
        }

        fn reload_asset(&mut self, path: &str) {
            self.shared.reload_asset(path);
        }

        fn clear_asset_cache(&mut self) {
            self.shared.clear_asset_cache();
        }

        fn push_clip_rect(&mut self, world_rect: [f64; 4]) {
            self.shared.push_clip_rect(world_rect);
        }

        fn pop_clip_rect(&mut self) {
            self.shared.pop_clip_rect();
        }
    };
}

pub(crate) use delegate_renderer2d_to_shared;
