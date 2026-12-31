import json

from django import forms
from django.http import JsonResponse
from django.urls import path
from django.views.decorators.http import require_GET, require_POST


class ItemForm(forms.Form):
    name = forms.CharField(min_length=2)
    email = forms.EmailField()
    quantity = forms.IntegerField(min_value=1)


@require_GET
def show(request, order):
    return JsonResponse({"id": order, "status": "paid", "total": 4990})


@require_POST
def add_item(request, order):
    form = ItemForm(json.loads(request.body))

    if not form.is_valid():
        return JsonResponse({"errors": form.errors}, status=422)

    return JsonResponse({"order": order, **form.cleaned_data}, status=201)


urlpatterns = [
    path("orders/<int:order>", show),
    path("orders/<int:order>/items", add_item),
]
