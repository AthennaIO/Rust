//! The words that tell one language from another. A word that two languages share, as
//! "total", is right in both. The plural of a thing is not needed here.

/// The words that join others, in English, Portuguese and Spanish.
// athenna-allow mixed_language: the words of each language
pub(super) const GRAMMAR: [&str; 3] = [
    "the is are was were be been of to and or when with without this that these those it its for \
     from by not no on in at as an if only then than every each has have had can cannot must may \
     will would should could into out after before because while where which who what how their \
     there they we you your our also more most less other same such so do does did but all any \
     some one two first last already never always again",
    "o os as um uma uns umas de do da dos das em no na nos nas ao aos à às e é são foi foram ser \
     está estão estava com sem para pra por pelo pela pelos pelas que quem qual quando onde como \
     porque pois então não sim já só também mais menos muito cada todo toda todos todas isso isto \
     esse essa este esta aquele ele ela eles elas seu sua seus suas dele dela nosso nossa se ou \
     mas nem ainda até depois antes sobre entre mesmo mesma outro outra nunca sempre aqui você \
     vocês tem têm pode podem deve precisa vai",
    "el la los las un una unos unas de del al en y es son fue fueron ser está están estaba con sin \
     para por que quien cual cuando donde como porque pues entonces no sí ya solo también más \
     menos muy cada todo toda todos todas eso esto ese esa este esta aquel él ella ellos ellas su \
     sus nuestro nuestra si o pero ni aún hasta después antes sobre entre mismo misma otro otra \
     nunca siempre aquí usted ustedes tiene tienen puede pueden debe necesita va",
];

/// The names of things: English, Portuguese and Spanish in each line. `-` is a word that is
/// common in any code, so it says nothing about the language.
// athenna-allow mixed_language: the words of each language
pub(super) const THINGS: &str = "\
customer cliente cliente
customers clientes clientes
company empresa empresa
patient paciente paciente
appointment consulta cita
appointments consultas citas
schedule agendamento -
- agenda agenda
note recado recado
gallery galeria galería
caption legenda leyenda
voice voz voz
project projeto proyecto
installment parcela cuota
invoice fatura factura
invoices faturas facturas
receipt recibo recibo
payment pagamento pago
payments pagamentos pagos
charge cobrança cobro
- cobranca -
purchase compra compra
purchases compras compras
sale venda venta
sales vendas ventas
- pedido pedido
- pedidos pedidos
product produto producto
products produtos productos
- preço precio
- preco precios
- valor valor
- valores valores
discount desconto descuento
- usuário usuario
- usuario usuarios
- usuários -
- senha contraseña
- nome nombre
- nomes nombres
surname sobrenome apellido
phone telefone teléfono
- celular celular
address endereço dirección
- endereco direccion
city cidade ciudad
street rua calle
neighborhood bairro barrio
country país país
- mensagem mensaje
- mensagens mensajes
notice aviso aviso
notices avisos avisos
reminder lembrete recordatorio
reminders lembretes recordatorios
- pendência pendiente
- pendencia pendientes
- tarefa tarea
- tarefas tareas
- dia dia
- dias dias
month mês mes
months meses meses
week semana semana
- ano año
- hoje hoy
yesterday ontem ayer
tomorrow amanhã mañana
- hora hora
- horas horas
- horário horario
- horario horarios
- horários -
employee funcionário empleado
- funcionario empleados
doctor médico médico
- medico medico
- serviço servicio
- servico servicios
- serviços -
- arquivo archivo
- arquivos archivos
- pasta carpeta
- imagem imagen
- imagens imagenes
photo foto foto
photos fotos fotos
- resposta respuesta
- respostas respuestas
- pergunta pregunta
- perguntas preguntas
- motivo motivo
- motivos motivos
reason razão razón
- quantidade cantidad
- lista -
- conta cuenta
- contas cuentas
- banco banco
bill boleto boleto
- saldo saldo
subscription assinatura suscripción
subscriber assinante suscriptor
- plano -
- planos planes
store loja tienda
stock estoque inventario
delivery entrega entrega
deliveries entregas entregas
supplier fornecedor proveedor
- contrato contrato
- contratos contratos
- busca búsqueda
- buscar buscar
- criar crear
- salvar guardar
- enviar enviar
- receber recibir
- apagar borrar
- atualizar actualizar
- calcular calcular
- pagar pagar
- cobrar cobrar
- cancelar cancelar
- confirmar confirmar
- validar validar
- remover eliminar
- adicionar agregar
- listar listar
- erro -
- erros errores
- ativo activo
- inativo inactivo
- cancelado cancelado
- pago pagado
- vencido vencido
- vencimento vencimiento
- aberto abierto
- fechado cerrado
- novo nuevo
- nova nueva
- início inicio
- fim -
- dono dueño
- equipe equipo
- relatório informe
- relatorio reporte
- configuração configuración
- configuracao configuracion
";
