def Link {
    number Value
    optional<Link> Next = null
}

Link last = Link { Value = 3 }
Link first = Link { Value = 1, Next = Link { Value = 2, Next = last } }

<< Dentro do while o item não é null, e mesmo assim pode receber o próximo.
number total = 0
optional<Link> item = first
while (item != null) {
    total += item.Value
    item = item.Next
}
post(total)
post(item == null)
