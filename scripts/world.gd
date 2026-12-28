extends Node3D


var _gen_rect: Rect2
var _view_rect: Rect2
var _open_error: String


# Keep the native renderer's shaders in scene dependency exports.
const FIELD_SHADER = preload("res://shaders/field.gdshader")
const SHADOW_SHADER = preload("res://shaders/field_shadow.gdshader")


func _enter_tree() -> void:
	_open_error = Context.open(get_viewport()).message
	if _open_error.is_empty():
		_open_error = Context.player.spawn().message
	if not _open_error.is_empty():
		process_mode = Node.PROCESS_MODE_DISABLED


func _ready() -> void:
	if _open_error.is_empty():
		return
	var dialog := AcceptDialog.new()
	dialog.process_mode = Node.PROCESS_MODE_ALWAYS
	dialog.title = "ワールドを開けません"
	dialog.dialog_text = _open_error
	dialog.set_autowrap(true)
	dialog.ok_button_text = "タイトルに戻る"
	dialog.confirmed.connect(_return_to_title)
	dialog.canceled.connect(_return_to_title)
	add_child(dialog)
	dialog.popup_centered.call_deferred(Vector2i(600, 0))


func _return_to_title() -> void:
	get_tree().change_scene_to_file("res://scenes/title.tscn")


func _process(delta: float) -> void:
	Context.process(delta)
	Context.world.generate(_gen_rect)
	Context.renderer.draw(_view_rect)


func _exit_tree() -> void:
	Context.close()


func _on_gen_rect_changed(rect: Rect2) -> void:
	_gen_rect = rect


func _on_view_rect_changed(rect: Rect2) -> void:
	_view_rect = rect