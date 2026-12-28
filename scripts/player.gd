extends Node3D


@export var camera: Camera3D
@export var gen_size_over: float
@export var view_size_over: float

var _scroll := log(32.0)
var _interpolated_scroll := log(32.0)

signal gen_rect_changed(rect: Rect2)
signal view_rect_changed(rect: Rect2)


func _process(delta) -> void:
	var move_input = Input.get_vector("left", "right", "down", "up")
	Context.player.queue_movement(move_input)

	var location = Context.player.get_position()

	if not get_viewport().gui_get_hovered_control() and Input.is_action_just_released("scroll_up"):
		_scroll = clamp(_scroll - 0.25, log(16.0), log(512.0))
	if not get_viewport().gui_get_hovered_control() and Input.is_action_just_released("scroll_down"):
		_scroll = clamp(_scroll + 0.25, log(16.0), log(512.0))
	_interpolated_scroll = lerp(_interpolated_scroll, _scroll, minf(delta * 10.0, 1.0))
	camera.size = exp(_interpolated_scroll)

	var viewport_size = self.get_viewport().size;
	if viewport_size.x > viewport_size.y:
		camera.keep_aspect = Camera3D.KEEP_WIDTH
	else:
		camera.keep_aspect = Camera3D.KEEP_HEIGHT
	camera.transform.origin.x = location.x
	camera.transform.origin.y = location.y

	gen_rect_changed.emit(area(location, gen_size_over))
	view_rect_changed.emit(area(location, view_size_over))


func area(center: Vector2, margin: float) -> Rect2:
	var half_size = Vector2.ONE * (camera.size * 0.5 + margin)
	return Rect2(center - half_size, half_size * 2.0)