import math
import pite


class Player(pite.CharacterBody2D):
    SPEED = 200.0

    def _ready(self) -> None:
        self._t = 0.0
        self.score = 0
        self.stack = self.get_node("RoverStack")
        self.lantern = self.get_node("Lantern")

    def _process(self, dt: float) -> None:
        self._t += dt
        vx, vy = pite.action.vector("left", "right", "up", "down")
        self.velocity = pite.Vec2(vx * self.SPEED, vy * self.SPEED)
        self.move_and_slide()

        if math.hypot(vx, vy) > 0.05:
            self.stack.rotation = math.atan2(vy, vx)

    def add_score(self) -> None:
        self.score += 1
        hud = self.get_node("../HudLayer/ScoreLabel")
        hud.text = f"Shards: {self.score}   |   WASD / Arrows to move"
