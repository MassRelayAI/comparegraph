def checkout(cart):
    total = 0
    for line in cart:
        total += line.price
        total += line.tax
    return total


def confirm(order):
    return order.id
