import math
import pite


class Crystal(pite.Area2D):
    SPOTS = [
        (160.0, -70.0),
        (-160.0, 80.0),
        (170.0, 90.0),
        (-150.0, -80.0),
        (0.0, -110.0),
    ]

    def _ready(self) -> None:
        self._idx = 0
        self._t = 0.0
        self.body_entered.connect(self._on_body_entered)

    #def _process(self, dt: float) -> None:
        #self._t += dt
        #self.get_node("CrystalSprite").rotation = math.sin(self._t * 2.0) * 0.18

    def _on_body_entered(self, body: str) -> None:
        if body == "Player":
            self.get_node("../Player").add_score()
            self._idx = (self._idx + 1) % len(self.SPOTS)
            nx, ny = self.SPOTS[self._idx]
            self.position = pite.Vec2(nx, ny)
