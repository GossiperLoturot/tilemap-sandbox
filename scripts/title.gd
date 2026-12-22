extends Node


@export var game_scene: PackedScene


func _ready() -> void:
	$UI/Center/Start.grab_focus()


func continue_game() -> void:
	get_tree().change_scene_to_packed(game_scene)
