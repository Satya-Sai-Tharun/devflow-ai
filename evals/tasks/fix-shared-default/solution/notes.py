class Note:
    def __init__(self, text, tags=None):
        self.text = text
        self.tags = [] if tags is None else tags

    def tag(self, name):
        if name not in self.tags:
            self.tags.append(name)
