import pite

class HeroController(pite.Node2D):
    def _ready(self):
        self.anim = self.get_node("Anim")
        self.label = self.get_node("StatusLabel")
        self.btn = self.get_node("JumpButton")
        self.btn.pressed.connect(self.trigger_jump)
        self.anim.animation_finished.connect(self.on_anim_finished)
        self.jumps = 0

    def _process(self, _delta):
        if pite.pressed.space:
            self.trigger_jump()

    def trigger_jump(self):
        self.anim.play("jump", custom_blend=0.1)
        self.anim.queue("idle")
        self.label.text = "Jumping..."

    def on_land(self, kind):
        self.jumps += 1
        self.label.text = f"Landed ({kind})! Jumps: {self.jumps}"

    def on_anim_finished(self, name):
        if name == "jump":
            self.anim.play("idle", custom_blend=0.15)
