extends Node3D


var _gen_rect: Rect2
var _view_rect: Rect2


# Keep the native renderer's shaders in scene dependency exports.
const FIELD_SHADER = preload("res://shaders/field.gdshader")
const SHADOW_SHADER = preload("res://shaders/field_shadow.gdshader")


func _enter_tree() -> void:
	Context.open(get_viewport())
	Context.spawn_player()


func _process(delta: float) -> void:
	Context.process(delta)
	Context.generate_field(_gen_rect)
	Context.draw_field(_view_rect)


func _exit_tree() -> void:
	Context.close()


func _on_gen_rect_changed(rect: Rect2) -> void:
	_gen_rect = rect


func _on_view_rect_changed(rect: Rect2) -> void:
	_view_rect = rect
