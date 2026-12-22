extends GridContainer

signal chosen(item: int)
const SLOT = preload("res://scenes/inventory_slot.tscn")
@export var capacity := 32
var icons := {}
var previous: Array = []

func _ready():
	for i in capacity:
		var slot = SLOT.instantiate()
		add_child(slot)
		slot.pressed.connect(func(): chosen.emit(slot.get_meta("item")))

func display(rows: Array, locked := false):
	if previous == [rows, locked]:
		return
	previous = [rows, locked]
	for i in capacity:
		var slot = get_child(i)
		slot.disabled = locked or i >= rows.size()
		if i >= rows.size():
			slot.icon = null
			slot.tooltip_text = ""
			slot.get_node("Count").text = ""
			continue
		var row = rows[i]
		slot.set_meta("item", row.kind)
		slot.icon = icons[row.kind][0]
		slot.tooltip_text = icons[row.kind][1]
		slot.get_node("Count").text = str(row.amount)
